//! Join a Wi-Fi network and read the ones this computer already knows, through NetworkManager's `nmcli`.
//! It runs as the user and needs no extra rights. The password goes to `nmcli` on its command line, which
//! other local users can see in the process list while it runs; that is how `nmcli` takes it.

use crate::ipc::Wifi;
use std::process::Command;

/// A network known to NetworkManager, with its password when it has one.
#[derive(Clone, PartialEq)]
pub struct Saved {
    pub wifi: Wifi,
    pub password: String,
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved").field("wifi", &self.wifi).field("has_password", &!self.password.is_empty()).finish()
    }
}

fn run(cmd: &mut Command) -> Result<String, String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let out = cmd.output().map_err(|e| format!("cannot run {name}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() { stdout.trim().to_owned() } else { err.trim().to_owned() };
        Err(format!("{name}: {msg}"))
    }
}

pub fn is_open(security: &str) -> bool {
    matches!(security.to_ascii_lowercase().as_str(), "none" | "nopass" | "open")
}

/// Connect now, and let NetworkManager remember the network.
pub fn join(w: &Wifi, password: &str) -> Result<(), String> {
    let mut c = Command::new("nmcli");
    c.args(["device", "wifi", "connect", &w.ssid]);
    if !is_open(&w.security) {
        c.args(["password", password]);
    }
    if w.hidden {
        c.args(["hidden", "yes"]);
    }
    run(&mut c).map(drop)
}

/// The arguments `nmcli -t` prints are separated by ':'; a ':' inside a field is written "\:".
fn split_terse(line: &str) -> (String, String) {
    let mut first = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    first.push(n);
                }
            }
            ':' => return (first, chars.collect()),
            c => first.push(c),
        }
    }
    (first, String::new())
}

/// Turn the values of one saved connection into a network; `None` for networks that have no password to share
/// (802.1X enterprise) or no name.
fn from_fields(ssid: &str, hidden: &str, mgmt: &str, psk: &str, wep: &str) -> Option<Saved> {
    if ssid.is_empty() {
        return None;
    }
    let (security, password) = match mgmt {
        "" => ("none", String::new()),
        "none" => ("wep", wep.to_owned()),
        "wpa-psk" | "sae" => ("wpa", psk.to_owned()),
        _ => return None,
    };
    Some(Saved { wifi: Wifi { ssid: ssid.to_owned(), security: security.into(), hidden: hidden == "yes" }, password })
}

/// The Wi-Fi networks NetworkManager has saved, with their passwords.
pub fn saved() -> Result<Vec<Saved>, String> {
    let list = run(Command::new("nmcli").args(["-t", "-f", "NAME,TYPE", "connection", "show"]))?;
    let mut out = Vec::new();
    for line in list.lines() {
        let (name, ty) = split_terse(line);
        if ty != "802-11-wireless" {
            continue;
        }
        let fields = "802-11-wireless.ssid,802-11-wireless.hidden,802-11-wireless-security.key-mgmt,802-11-wireless-security.psk,802-11-wireless-security.wep-key0";
        let Ok(v) = run(Command::new("nmcli").args(["-s", "-t", "-g", fields, "connection", "show", "id", &name])) else { continue };
        let l: Vec<&str> = v.lines().map(str::trim).collect();
        let get = |i: usize| l.get(i).copied().unwrap_or("");
        if let Some(s) = from_fields(get(0), get(1), get(2), get(3), get(4)) {
            out.push(s);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terse_fields_unescape_colons() {
        assert_eq!(split_terse("Home\\:5G:802-11-wireless"), ("Home:5G".into(), "802-11-wireless".into()));
        assert_eq!(split_terse("lo:loopback"), ("lo".into(), "loopback".into()));
    }

    #[test]
    fn saved_networks_map_to_security() {
        let w = from_fields("Home", "no", "wpa-psk", "secret-pass", "").unwrap();
        assert_eq!((w.wifi.security.as_str(), w.password.as_str(), w.wifi.hidden), ("wpa", "secret-pass", false));
        let s = from_fields("Cafe", "yes", "sae", "p", "").unwrap();
        assert_eq!((s.wifi.security.as_str(), s.wifi.hidden), ("wpa", true));
        let o = from_fields("Open", "no", "", "", "").unwrap();
        assert_eq!((o.wifi.security.as_str(), o.password.as_str()), ("none", ""));
        let wep = from_fields("Old", "no", "none", "", "abcde").unwrap();
        assert_eq!((wep.wifi.security.as_str(), wep.password.as_str()), ("wep", "abcde"));
        assert!(from_fields("Work", "no", "wpa-eap", "", "").is_none());
        assert!(from_fields("", "no", "wpa-psk", "x", "").is_none());
    }

    #[test]
    fn debug_hides_the_password() {
        let s = from_fields("Home", "no", "wpa-psk", "secret-pass", "").unwrap();
        assert!(!format!("{s:?}").contains("secret-pass"));
    }
}
