//! Pure logic for the management window's lists and forms: discovered devices, the device list, password
//! entry validation, backup passphrases, the hotkey table. No OS calls, so it is tested on every platform.

use hush_client::models::{Device, Discovered, Peer};
use std::net::{IpAddr, SocketAddr};

pub const DEFAULT_PORT: u16 = 4433;

// ---- joining: what to offer ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub key: String,
    /// First reachable-looking address (the daemon tries every advertised address when joining).
    pub address: String,
    pub detail: String,
}

/// Devices worth offering as "join this one": they already belong to a network (only such a device can approve
/// us), and are not this device itself.
pub fn candidates(found: &[Discovered], own_key: &str) -> Vec<Candidate> {
    let mut v: Vec<Candidate> = found
        .iter()
        .filter(|d| !d.net.is_empty() && d.key != own_key)
        .map(|d| Candidate {
            name: d.name.clone(),
            key: d.key.clone(),
            address: d.addrs.first().cloned().unwrap_or_default(),
            detail: format!("{} · {}", short_key(&d.key), if d.addrs.is_empty() { "no address".to_owned() } else { d.addrs.join(", ") }),
        })
        .collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.key.cmp(&b.key)));
    v
}

pub fn short_key(key: &str) -> String {
    key.chars().take(8).collect()
}

/// Parse what the user typed as the address of another device: `192.168.1.10`, `192.168.1.10:4433`,
/// `[fe80::1]:4433`. A bare IP gets the default port.
pub fn parse_address(text: &str) -> Result<String, &'static str> {
    let t = text.trim();
    if t.is_empty() {
        return Err("Enter the other device's address, for example 192.168.1.10:4433.");
    }
    if let Ok(sa) = t.parse::<SocketAddr>() {
        return Ok(sa.to_string());
    }
    if let Ok(ip) = t.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, DEFAULT_PORT).to_string());
    }
    Err("That does not look like an address. Use an IP address and port, for example 192.168.1.10:4433.")
}

// ---- devices -------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub key: String,
    pub name: String,
    pub detail: String,
    pub state: String,
    pub this_device: bool,
    pub online: bool,
}

/// Merge the identity's certificates (`devices`) with live connection state (`peers`).
pub fn device_rows(devices: &[Device], peers: &[Peer]) -> Vec<DeviceRow> {
    let mut rows: Vec<DeviceRow> = devices
        .iter()
        .map(|d| {
            let online = d.this || peers.iter().any(|p| p.key == d.key && p.connected);
            DeviceRow {
                key: d.key.clone(),
                name: d.name.clone(),
                detail: short_key(&d.key),
                state: if d.this { "This device".to_owned() } else if online { "Connected".to_owned() } else { "Offline".to_owned() },
                this_device: d.this,
                online,
            }
        })
        .collect();
    // This device first, then the others by name.
    rows.sort_by(|a, b| b.this_device.cmp(&a.this_device).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    rows
}

/// What removing a device does, and does not do. Shown before the user confirms.
pub fn removal_text(name: &str) -> String {
    format!(
        "Your other devices will stop trusting {name}, and new passwords will use a new key that {name} never receives.\n\n\
         It keeps everything it already had: passwords and clips that were synced to it before now stay readable on it. \
         If it was lost or stolen, also change the passwords that mattered."
    )
}

// ---- passwords: the add/edit form ----------------------------------------------------------------

#[derive(Clone, Default, PartialEq, Eq)]
pub struct EntryForm {
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl std::fmt::Debug for EntryForm {
    // Never print the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryForm").field("title", &self.title).finish_non_exhaustive()
    }
}

impl EntryForm {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.title.trim().is_empty() {
            return Err("Give the login a name.");
        }
        if self.password.is_empty() {
            return Err("Enter a password.");
        }
        Ok(())
    }
}

// ---- backups -------------------------------------------------------------------------------------

pub const MIN_BACKUP_PASSPHRASE: usize = 8;

/// An export passphrase must be typed twice and be long enough to be worth having.
pub fn backup_passphrase(first: &str, second: &str) -> Result<(), &'static str> {
    if first.is_empty() {
        return Err("Choose a passphrase for the backup.");
    }
    if first.chars().count() < MIN_BACKUP_PASSPHRASE {
        return Err("Use at least 8 characters.");
    }
    if first != second {
        return Err("The two entries are different.");
    }
    Ok(())
}

pub fn backup_file_name(date: &str) -> String {
    format!("hush-backup-{date}.hush")
}

/// Shown after a CSV import: the file holds every password in plain text.
pub fn csv_reminder(count: usize, file: &str) -> String {
    format!("Imported {count} logins. The file {file} holds all your passwords in plain text: delete it now.")
}

// ---- settings ------------------------------------------------------------------------------------

/// The global shortcuts, as shown in Settings. They are fixed in this version.
pub const HOTKEYS: [(&str, &str); 3] = [
    ("Paste the newest clip from another device", "Ctrl+Alt+V"),
    ("Open the clips picker", "Ctrl+Alt+Shift+V"),
    ("Open the passwords picker", "Ctrl+Alt+P"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, key: &str, net: &str, addrs: &[&str]) -> Discovered {
        Discovered { name: name.into(), key: key.into(), net: net.into(), addrs: addrs.iter().map(|s| s.to_string()).collect(), ours: false }
    }

    #[test]
    fn only_devices_that_can_approve_us_are_offered() {
        let list = vec![
            found("iPad", "bb22bb22bb22", "n1", &["192.168.1.9:4433"]),
            found("MacBook Pro", "aa11aa11aa11", "n1", &["192.168.1.2:4433", "10.0.0.2:4433"]),
            found("New phone", "cc33cc33cc33", "", &["192.168.1.7:4433"]), // no identity yet: cannot approve
            found("This PC", "dd44dd44dd44", "n1", &["192.168.1.3:4433"]),
        ];
        let c = candidates(&list, "dd44dd44dd44");
        assert_eq!(c.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["iPad", "MacBook Pro"], "sorted, without ourselves or identity-less devices");
        assert_eq!(c[1].address, "192.168.1.2:4433");
        assert!(c[1].detail.contains("aa11aa11") && c[1].detail.contains("10.0.0.2:4433"));
    }

    #[test]
    fn a_device_without_addresses_is_still_listed_but_says_so() {
        let c = candidates(&[found("Ghost", "ee", "n1", &[])], "me");
        assert_eq!(c.len(), 1);
        assert!(c[0].detail.contains("no address"));
    }

    #[test]
    fn addresses_are_parsed_forgivingly() {
        assert_eq!(parse_address(" 192.168.1.10:4433 ").unwrap(), "192.168.1.10:4433");
        assert_eq!(parse_address("192.168.1.10").unwrap(), "192.168.1.10:4433", "a bare IP gets the default port");
        assert_eq!(parse_address("100.64.0.7:9000").unwrap(), "100.64.0.7:9000");
        assert_eq!(parse_address("[::1]:4433").unwrap(), "[::1]:4433");
        assert_eq!(parse_address("[::1]").unwrap(), "[::1]:4433");
        assert!(parse_address("").is_err());
        assert!(parse_address("my-laptop").is_err(), "names are chosen from the list, not typed");
        assert!(parse_address("192.168.1.10:99999").is_err());
    }

    fn dev(name: &str, key: &str, this: bool) -> Device {
        Device { name: name.into(), key: key.into(), issued_ms: 0, this }
    }

    fn peer(name: &str, key: &str, connected: bool) -> Peer {
        Peer { name: name.into(), key: key.into(), connected, addrs: vec![] }
    }

    #[test]
    fn devices_show_connection_state_and_this_device_comes_first() {
        let devices = vec![dev("iPad", "bb", false), dev("MacBook Pro", "aa", true), dev("Pixel 9", "cc", false)];
        let peers = vec![peer("iPad", "bb", true), peer("Pixel 9", "cc", false)];
        let rows = device_rows(&devices, &peers);
        assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["MacBook Pro", "iPad", "Pixel 9"]);
        assert_eq!(rows[0].state, "This device");
        assert_eq!((rows[1].state.as_str(), rows[1].online), ("Connected", true));
        assert_eq!((rows[2].state.as_str(), rows[2].online), ("Offline", false));
    }

    #[test]
    fn removal_says_what_it_does_not_do() {
        let t = removal_text("iPad");
        assert!(t.contains("stop trusting iPad") && t.contains("new key"));
        assert!(t.contains("keeps everything it already had"), "the limit of removal must be stated");
    }

    #[test]
    fn the_entry_form_needs_a_name_and_a_password() {
        let mut f = EntryForm { title: "  ".into(), password: "pw".into(), ..Default::default() };
        assert!(f.validate().is_err());
        f.title = "GitHub".into();
        assert!(f.validate().is_ok());
        f.password.clear();
        assert!(f.validate().is_err());
        assert!(!format!("{:?}", EntryForm { password: "hunter2".into(), ..Default::default() }).contains("hunter2"));
    }

    #[test]
    fn backup_passphrases_are_checked() {
        assert!(backup_passphrase("", "").is_err());
        assert!(backup_passphrase("short", "short").is_err());
        assert!(backup_passphrase("long enough pass", "long enough pasz").is_err());
        assert!(backup_passphrase("long enough pass", "long enough pass").is_ok());
        assert!(backup_passphrase("zażółć gęślą", "zażółć gęślą").is_ok(), "length counts characters, not bytes");
    }

    #[test]
    fn messages_for_files() {
        assert_eq!(backup_file_name("2026-12-04"), "hush-backup-2026-12-04.hush");
        assert!(csv_reminder(6, "passwords.csv").contains("delete it now"));
    }

    #[test]
    fn hotkeys_are_listed() {
        assert!(HOTKEYS.iter().any(|(_, k)| *k == "Ctrl+Alt+P"));
    }
}
