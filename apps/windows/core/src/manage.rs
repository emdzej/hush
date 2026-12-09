//! Pure logic for the management window's lists and forms: discovered devices, the device list, password
//! entry validation, backup passphrases, the hotkey table. No OS calls, so it is tested on every platform.

use crate::display;
use hush_client::models::{ClipSummary, Device, Discovered, EntrySummary, Peer};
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
        // Listed by identity ("Alex, via MacBook Pro"), so you can tell what you are joining.
        .map(|d| Candidate {
            name: if d.identity_name.is_empty() { d.name.clone() } else { d.identity_name.clone() },
            key: d.key.clone(),
            address: d.addrs.first().cloned().unwrap_or_default(),
            detail: format!("{}{} · {}", if d.identity_name.is_empty() { String::new() } else { format!("via {} · ", d.name) }, short_key(&d.key),
                            if d.addrs.is_empty() { "no address".to_owned() } else { d.addrs.join(", ") }),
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
        return Err(crate::i18n::tr("Enter the other device's address, for example 192.168.1.10:4433."));
    }
    if let Ok(sa) = t.parse::<SocketAddr>() {
        return Ok(sa.to_string());
    }
    if let Ok(ip) = t.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, DEFAULT_PORT).to_string());
    }
    Err(crate::i18n::tr("That does not look like an address. Use an IP address and port, for example 192.168.1.10:4433."))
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
                state: crate::i18n::tr(if d.this { "This device" } else if online { "Connected" } else { "Offline" }).to_owned(),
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
         When it next comes online it erases its passwords and clips. One in someone else's hands may not come online \
         again, so if it was lost or stolen, also change the passwords that mattered."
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
    /// Extra labelled values, blank rows already dropped.
    pub fields: Vec<hush_client::FieldDto>,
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
            return Err(crate::i18n::tr("Give the login a name."));
        }
        if self.fields.iter().any(|f| f.label.trim().is_empty()) {
            return Err(crate::i18n::tr("Every field needs a label."));
        }
        let labels: Vec<String> = self.fields.iter().map(|f| f.label.trim().to_lowercase()).collect();
        if labels.iter().collect::<std::collections::HashSet<_>>().len() != labels.len() {
            return Err(crate::i18n::tr("Two fields have the same label."));
        }
        // A key or other credential may have only fields; it still needs something worth keeping.
        if self.password.is_empty() && !self.fields.iter().any(|f| !f.value.is_empty()) {
            return Err(crate::i18n::tr("Enter a password, or a field with a value."));
        }
        Ok(())
    }
}

// ---- backups -------------------------------------------------------------------------------------

pub const MIN_BACKUP_PASSPHRASE: usize = 8;

/// An export passphrase must be typed twice and be long enough to be worth having.
pub fn backup_passphrase(first: &str, second: &str) -> Result<(), &'static str> {
    if first.is_empty() {
        return Err(crate::i18n::tr("Choose a passphrase for the backup."));
    }
    if first.chars().count() < MIN_BACKUP_PASSPHRASE {
        return Err(crate::i18n::tr("Use at least 8 characters."));
    }
    if first != second {
        return Err(crate::i18n::tr("The two entries are different."));
    }
    Ok(())
}

pub fn backup_file_name(date: &str) -> String {
    format!("hush-backup-{date}.hush")
}

/// Shown after a CSV import: the file holds every password in plain text.
pub fn csv_reminder(count: usize, file: &str) -> String {
    crate::trf!("Imported {count} logins. The file {file} holds all your passwords in plain text: delete it now.", count = count, file = file)
}

// ---- lists ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: &'static str,
    /// Right-hand state label: empty when the content is here.
    pub state: &'static str,
    pub dim: bool,
    pub pinned: bool,
}

/// The clips list as the window shows it: filtered by the search box, newest first (the daemon's order).
pub fn clip_rows(clips: &[ClipSummary], query: &str, now_ms: u64) -> Vec<ClipRow> {
    display::filter_clips(clips, query)
        .iter()
        .map(|c| {
            let st = display::state(c);
            ClipRow {
                id: c.id.clone(),
                title: display::title(c),
                subtitle: display::subtitle(c, now_ms),
                badge: match display::kind(&c.mime) {
                    display::Kind::Text => "TXT",
                    display::Kind::Image => "IMG",
                    display::Kind::File => "FILE",
                },
                state: match st {
                    display::ClipState::Ready => "",
                    display::ClipState::OnDemand => crate::i18n::tr("On demand"),
                    display::ClipState::DeviceOffline => crate::i18n::tr("Device offline"),
                },
                dim: st == display::ClipState::DeviceOffline,
                pinned: c.pinned,
            }
        })
        .collect()
}

pub fn clips_empty_text(total: usize, query: &str) -> &'static str {
    if total > 0 && !query.trim().is_empty() {
        crate::i18n::tr("No clips match your search.")
    } else {
        crate::i18n::tr("Nothing was copied on your devices in the last 24 hours. Copy something and it shows up here.")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginRow {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// A Wi-Fi network rather than a login.
    pub wifi: bool,
}

pub fn login_rows(entries: &[EntrySummary], query: &str) -> Vec<LoginRow> {
    display::filter_entries(entries, query)
        .into_iter()
        .map(|e| {
            let host = display::context::host(&e.url);
            // An entry without a username shows its first field's label instead.
            let who = if e.username.is_empty() { e.fields.first().cloned().unwrap_or_default() } else { e.username.clone() };
            let subtitle = if e.wifi { crate::i18n::tr("Wi-Fi network").to_owned() } else { match (who.is_empty(), host.is_empty()) {
                (false, false) => format!("{who} · {host}"),
                (false, true) => who,
                (true, false) => host,
                (true, true) => String::new(),
            } };
            LoginRow { id: e.id, title: if e.title.is_empty() { crate::i18n::tr("(no name)").to_owned() } else { e.title }, subtitle, wifi: e.wifi }
        })
        .collect()
}

/// A QR code as an RGBA image: `scale` pixels per module, dark on white, with the 4-module quiet zone cameras need.
/// Returns the side length in pixels and the pixels.
pub fn qr_rgba(size: usize, modules: &[bool], scale: usize) -> (usize, Vec<u8>) {
    let side = (size + 8) * scale;
    let mut px = vec![255u8; side * side * 4];
    if modules.len() != size * size {
        return (side, px);
    }
    for y in 0..size {
        for x in 0..size {
            if !modules[y * size + x] {
                continue;
            }
            for dy in 0..scale {
                let row = ((y + 4) * scale + dy) * side;
                for dx in 0..scale {
                    let i = (row + (x + 4) * scale + dx) * 4;
                    px[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
    }
    (side, px)
}

/// The security choices in the Wi-Fi form, in order: what hushd expects, and the label shown.
pub const WIFI_SECURITY: [&str; 3] = ["wpa", "wep", "none"];

pub fn wifi_security_index(s: &str) -> i32 {
    WIFI_SECURITY.iter().position(|x| *x == s).unwrap_or(0) as i32
}

pub fn wifi_security_label(s: &str) -> &'static str {
    match s {
        "wep" => "WEP",
        "none" => crate::i18n::tr("Open (no password)"),
        _ => "WPA/WPA2/WPA3",
    }
}

/// What is wrong with the Wi-Fi form, if anything (hushd checks the details again).
pub fn wifi_form_problem(ssid: &str, security: &str, password: &str) -> Option<&'static str> {
    if ssid.trim().is_empty() {
        return Some(crate::i18n::tr("Enter the network's name."));
    }
    if security != "none" && password.is_empty() {
        return Some(crate::i18n::tr("Enter the network's password."));
    }
    None
}

pub fn logins_empty_text(total: usize, query: &str) -> &'static str {
    if total > 0 && !query.trim().is_empty() {
        crate::i18n::tr("No logins match your search.")
    } else {
        crate::i18n::tr("No logins yet. Add one, or import a CSV from Apple Passwords or another password manager.")
    }
}

// ---- files ---------------------------------------------------------------------------------------

/// The MIME type to announce for a file chosen in the file dialog.
pub fn mime_for_name(name: &str) -> &'static str {
    match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tif") | Some("tiff") => "image/tiff",
        Some("pdf") => "application/pdf",
        Some("txt") | Some("md") | Some("log") => "text/plain",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Largest file the window sends (the daemon's own limit is the same default).
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// `YYYY-MM-DD` (UTC) for a Unix time in milliseconds. Used in the backup file name.
pub fn date_ymd(unix_ms: u64) -> String {
    // Howard Hinnant's civil-from-days algorithm.
    let days = (unix_ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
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
        Discovered { name: name.into(), identity_name: String::new(), key: key.into(), net: net.into(), addrs: addrs.iter().map(|s| s.to_string()).collect(), ours: false }
    }

    #[test]
    fn wifi_rows_qr_and_form_checks() {
        let e = EntrySummary { id: "w".into(), title: "Home".into(), url: String::new(), username: String::new(), has_otp: false, wifi: true, fields: vec![], has_password: true };
        let r = login_rows(&[e], "");
        assert!(r[0].wifi);
        assert_eq!(r[0].subtitle, "Wi-Fi network");
        let (side, px) = qr_rgba(2, &[true, false, false, true], 3);
        assert_eq!(side, 30);
        let at = |x: usize, y: usize| px[(y * side + x) * 4];
        assert_eq!((at(0, 0), at(12, 12), at(15, 12), at(15, 15)), (255, 0, 255, 0), "quiet zone white, modules where set");
        assert_eq!(wifi_security_index("wep"), 1);
        assert_eq!(wifi_security_index("bogus"), 0);
        assert!(wifi_form_problem(" ", "wpa", "x").is_some());
        assert!(wifi_form_problem("Home", "wpa", "").is_some());
        assert!(wifi_form_problem("Home", "none", "").is_none());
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
        assert!(t.contains("change the passwords that mattered"), "the limit of removal must be stated");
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
        let field = |l: &str, v: &str| hush_client::FieldDto { label: l.into(), value: v.into(), secret: true };
        let mut key = EntryForm { title: "AWS".into(), fields: vec![field("Access key ID", "AKIA")], ..Default::default() };
        assert_eq!(key.validate(), Ok(()), "a key needs no password");
        key.fields.push(field(" ", "orphan"));
        assert!(key.validate().is_err());
        key.fields[1].label = "access key id".into();
        assert!(key.validate().is_err(), "labels are unique, ignoring case");
        key.fields = vec![field("Access key ID", "")];
        assert!(key.validate().is_err(), "nothing worth keeping");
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

    fn clip(id: &str, mime: &str, cached: bool, online: bool, snippet: Option<&str>) -> ClipSummary {
        ClipSummary {
            id: id.into(),
            origin: "o".into(),
            origin_name: "iPad".into(),
            created_ms: 1_000,
            mime: mime.into(),
            size: 2048,
            name: None,
            secret: false,
            snippet: snippet.map(str::to_owned),
            cached,
            pinned: false,
            online,
        }
    }

    #[test]
    fn clip_rows_carry_state_badge_and_dimming() {
        let clips = vec![
            clip("a", "text/plain", true, true, Some("https://example.com/pricing")),
            clip("b", "image/png", false, true, None),
            clip("c", "application/pdf", false, false, None),
        ];
        let rows = clip_rows(&clips, "", 61_000);
        assert_eq!(rows.iter().map(|r| (r.badge, r.state, r.dim)).collect::<Vec<_>>(), vec![("TXT", "", false), ("IMG", "On demand", false), ("FILE", "Device offline", true)]);
        assert_eq!(rows[0].title, "https://example.com/pricing");
        assert!(rows[0].subtitle.starts_with("iPad · 1 min ago"));
        assert_eq!(clip_rows(&clips, "pricing", 0).len(), 1, "search filters");
        assert_eq!(clips_empty_text(3, "zzz"), "No clips match your search.");
        assert!(clips_empty_text(0, "").contains("last 24 hours"));
    }

    #[test]
    fn login_rows_show_username_and_site() {
        let e = |id: &str, title: &str, url: &str, user: &str| EntrySummary { id: id.into(), title: title.into(), url: url.into(), username: user.into(), has_otp: false, wifi: false, fields: vec![], has_password: true };
        let rows = login_rows(&[e("1", "GitHub", "https://github.com/login", "alex"), e("2", "", "", ""), e("3", "Bank", "", "me")], "");
        assert_eq!(rows[0].subtitle, "alex · github.com");
        assert_eq!(rows[1].title, "(no name)");
        assert_eq!(rows[2].subtitle, "me");
        assert_eq!(login_rows(&[e("1", "GitHub", "https://github.com", "alex")], "bank").len(), 0);
        assert!(logins_empty_text(0, "").contains("Add one"));
    }

    #[test]
    fn mime_types_by_extension() {
        assert_eq!(mime_for_name("Photo.JPG"), "image/jpeg");
        assert_eq!(mime_for_name("report.pdf"), "application/pdf");
        assert_eq!(mime_for_name("noextension"), "application/octet-stream");
        assert_eq!(mime_for_name("archive.tar.gz"), "application/octet-stream");
    }

    #[test]
    fn dates_are_calendar_correct() {
        assert_eq!(date_ymd(0), "1970-01-01");
        assert_eq!(date_ymd(951_782_400_000), "2000-02-29", "a leap day");
        assert_eq!(date_ymd(1_764_806_400_000), "2025-12-04");
        assert_eq!(date_ymd(1_798_675_200_000), "2026-12-31");
        assert_eq!(date_ymd(1_798_761_599_999), "2026-12-31", "the last millisecond of the year");
        assert_eq!(date_ymd(1_798_761_600_000), "2027-01-01");
    }

    #[test]
    fn hotkeys_are_listed() {
        assert!(HOTKEYS.iter().any(|(_, k)| *k == "Ctrl+Alt+P"));
    }

    #[test]
    fn candidates_are_listed_by_identity_name_with_the_device_underneath() {
        let mut d = found("MacBook Pro", "abcdef0123", "net1", &["10.0.0.2:4433"]);
        d.identity_name = "Alex".into();
        let c = candidates(&[d], "mine");
        assert_eq!(c[0].name, "Alex");
        assert!(c[0].detail.starts_with("via MacBook Pro · abcdef01"), "{}", c[0].detail);
    }
}
