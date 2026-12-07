//! Join a Wi-Fi network, and read the networks this computer already knows, through the system's own tools:
//! `networksetup` on macOS, NetworkManager's `nmcli` on Linux, `netsh wlan` on Windows. They run as the user;
//! nothing here needs administrator rights except reading a saved password on macOS, which the system asks for.
//!
//! Passwords never go on a command line, where other users can read them from the process list (M16): `nmcli`
//! reads it on standard input, macOS joins through CoreWLAN, and Windows profiles go through the WLAN API in
//! memory. The phones use their platform APIs.

use crate::protocol::WifiDto;
use std::process::Command;

/// A network known to this computer, with its password when the system would give it.
#[derive(Clone, PartialEq)]
pub struct Saved {
    pub wifi: WifiDto,
    pub password: String,
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved").field("wifi", &self.wifi).field("has_password", &!self.password.is_empty()).finish()
    }
}

#[cfg_attr(not(any(target_os = "macos", target_os = "linux", windows)), allow(dead_code))]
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

/// Run with `input` written to standard input (a password the tool asks for), never on the command line.
#[cfg(target_os = "linux")]
fn run_with_input(cmd: &mut Command, input: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("cannot run {name}: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let out = child.wait_with_output().map_err(|e| format!("cannot run {name}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("{name}: {}", if err.trim().is_empty() { stdout.trim() } else { err.trim() }))
    }
}

#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
fn is_open(w: &WifiDto) -> bool {
    matches!(w.security.to_ascii_lowercase().as_str(), "none" | "nopass" | "open")
}

/// Connect to the network now (and let the system remember it).
pub fn join(w: &WifiDto, password: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // CoreWLAN takes the password in memory. It needs to see the network to join it; when macOS hides network
        // names (Location Services off for Hush), it cannot, and only then is `networksetup` used, which takes the
        // password on its command line.
        match mac_associate(&w.ssid, w.hidden, (!is_open(w)).then_some(password)) {
            Ok(()) => return Ok(()),
            Err(MacJoin::Failed(e)) => return Err(e),
            Err(MacJoin::NotVisible) => {}
        }
        let iface = mac_wifi_interface()?;
        let mut c = Command::new("networksetup");
        c.args(["-setairportnetwork", &iface, &w.ssid]);
        if !is_open(w) {
            c.arg(password);
        }
        let out = run(&mut c)?;
        // networksetup exits 0 even when it fails to join; it says so on stdout.
        if out.to_ascii_lowercase().contains("could not") || out.to_ascii_lowercase().contains("failed") {
            return Err(out.trim().to_owned());
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        // `--ask` makes nmcli prompt for the missing password, which it then reads from standard input.
        let mut c = Command::new("nmcli");
        if !is_open(w) {
            c.arg("--ask");
        }
        c.args(["device", "wifi", "connect", &w.ssid]);
        if w.hidden {
            c.args(["hidden", "yes"]);
        }
        if is_open(w) { run(&mut c).map(drop) } else { run_with_input(&mut c, password).map(drop) }
    }
    #[cfg(windows)]
    {
        // The profile, password included, goes to Windows in memory; only the connect command runs `netsh`.
        crate::wlan_win::set_profile(&windows_profile(w, password))?;
        run(Command::new("netsh").args(["wlan", "connect"]).arg(format!("name={}", w.ssid)).arg(format!("ssid={}", w.ssid))).map(drop)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (w, password);
        Err("joining Wi-Fi is not supported here".into())
    }
}

/// The Wi-Fi networks this computer has saved, with passwords. On macOS the system keeps them in a keychain
/// that asks for your password, so only `only` (one network, by name) is read there.
pub fn saved(only: Option<&str>) -> Result<Vec<Saved>, String> {
    #[cfg(target_os = "macos")]
    {
        let ssid = only.ok_or("on macOS, name the network to import: the system asks for your password for each one")?;
        let pw = run(Command::new("security").args(["find-generic-password", "-D", "AirPort network password", "-a", ssid, "-w"]))
            .map_err(|_| format!("no saved password for '{ssid}' (or access was refused)"))?;
        Ok(vec![Saved { wifi: WifiDto { ssid: ssid.to_owned(), security: "wpa".into(), hidden: false }, password: pw.trim_end_matches('\n').to_owned() }])
    }
    #[cfg(target_os = "linux")]
    {
        let list = run(Command::new("nmcli").args(["-t", "-f", "NAME,TYPE", "connection", "show"]))?;
        let mut out = Vec::new();
        for line in list.lines() {
            let (name, ty) = split_terse(line);
            if ty != "802-11-wireless" {
                continue;
            }
            let fields = "802-11-wireless.ssid,802-11-wireless.hidden,802-11-wireless-security.key-mgmt,802-11-wireless-security.psk,802-11-wireless-security.wep-key0";
            let Ok(v) = run(Command::new("nmcli").args(["-s", "-t", "-g", fields, "connection", "show", "id", &name])) else { continue };
            let l: Vec<&str> = v.lines().collect();
            let get = |i: usize| l.get(i).map(|s| s.trim().to_owned()).unwrap_or_default();
            let (ssid, hidden, mgmt) = (get(0), get(1) == "yes", get(2));
            if only.is_some_and(|o| o != ssid) || ssid.is_empty() {
                continue;
            }
            let (security, password) = match mgmt.as_str() {
                "" => ("none", String::new()),
                "none" => ("wep", get(4)),
                "wpa-psk" | "sae" => ("wpa", get(3)),
                _ => continue, // enterprise (802.1X) networks: not a password to share
            };
            out.push(Saved { wifi: WifiDto { ssid, security: security.into(), hidden }, password });
        }
        Ok(out)
    }
    #[cfg(windows)]
    {
        // Profiles as XML from the WLAN API, in memory: unlike `netsh wlan export key=clear`, nothing with a
        // password is written to disk (M16). The XML is the same in every Windows language.
        let mut out = Vec::new();
        for x in crate::wlan_win::profiles()? {
            if let Some(s) = parse_windows_profile(&x) {
                if only.map_or(true, |o| o == s.wifi.ssid) {
                    out.push(s);
                }
            }
        }
        Ok(out)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = only;
        Err("reading saved Wi-Fi is not supported here".into())
    }
}

#[cfg(target_os = "macos")]
enum MacJoin {
    /// CoreWLAN does not see the network (names hidden without Location Services, or out of range).
    NotVisible,
    Failed(String),
}

/// Join through CoreWLAN: scan for the network by name, then associate with the password, all in this process.
#[cfg(target_os = "macos")]
fn mac_associate(ssid: &str, hidden: bool, password: Option<&str>) -> Result<(), MacJoin> {
    use objc2_core_wlan::CWWiFiClient;
    use objc2_foundation::NSString;
    let name = NSString::from_str(ssid);
    // SAFETY: plain CoreWLAN calls on the shared client; every object is retained for the duration.
    unsafe {
        let iface = CWWiFiClient::sharedWiFiClient().interface().ok_or(MacJoin::NotVisible)?;
        let found = iface.scanForNetworksWithName_includeHidden_error(Some(&name), hidden).map_err(|_| MacJoin::NotVisible)?;
        let net = found.anyObject().ok_or(MacJoin::NotVisible)?;
        let pw = password.map(NSString::from_str);
        iface.associateToNetwork_password_error(&net, pw.as_deref()).map_err(|e| MacJoin::Failed(e.localizedDescription().to_string()))
    }
}

#[cfg(target_os = "macos")]
fn mac_wifi_interface() -> Result<String, String> {
    let ports = run(Command::new("networksetup").arg("-listallhardwareports"))?;
    let mut lines = ports.lines();
    while let Some(l) = lines.next() {
        if l.starts_with("Hardware Port:") && (l.contains("Wi-Fi") || l.contains("AirPort")) {
            if let Some(dev) = lines.next().and_then(|d| d.strip_prefix("Device:")) {
                return Ok(dev.trim().to_owned());
            }
        }
    }
    Err("this Mac has no Wi-Fi interface".into())
}

/// `nmcli -t` escapes ':' inside a field as "\:".
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn split_terse(line: &str) -> (String, String) {
    let mut fields = vec![String::new()];
    let mut it = line.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => fields.last_mut().unwrap().extend(it.next()),
            ':' => fields.push(String::new()),
            _ => fields.last_mut().unwrap().push(c),
        }
    }
    let ty = fields.pop().unwrap_or_default();
    (fields.join(":"), ty)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// A WLAN profile for `netsh wlan add profile`. The SSID goes in as hex too, so non-ASCII names match.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_profile(w: &WifiDto, password: &str) -> String {
    let hex: String = w.ssid.bytes().map(|b| format!("{b:02X}")).collect();
    let (auth, enc, key) = match w.security.to_ascii_lowercase().as_str() {
        "none" | "nopass" | "open" => ("open", "none", None),
        "wep" => ("open", "WEP", Some("networkKey")),
        _ => ("WPA2PSK", "AES", Some(if password.len() == 64 { "networkKey" } else { "passPhrase" })),
    };
    let shared = key.map_or(String::new(), |k| {
        format!("<sharedKey><keyType>{k}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", xml_escape(password))
    });
    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
<name>{name}</name>
<SSIDConfig><SSID><hex>{hex}</hex><name>{name}</name></SSID><nonBroadcast>{hidden}</nonBroadcast></SSIDConfig>
<connectionType>ESS</connectionType>
<connectionMode>auto</connectionMode>
<MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{enc}</encryption><useOneX>false</useOneX></authEncryption>{shared}</security></MSM>
</WLANProfile>"#,
        name = xml_escape(&w.ssid),
        hidden = w.hidden,
    )
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_windows_profile(xml: &str) -> Option<Saved> {
    fn tag<'a>(s: &'a str, t: &str) -> Option<&'a str> {
        let a = s.find(&format!("<{t}>"))? + t.len() + 2;
        let b = s[a..].find(&format!("</{t}>"))? + a;
        Some(&s[a..b])
    }
    let unescape = |s: &str| s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    let ssid_block = tag(xml, "SSID")?;
    let ssid = match tag(ssid_block, "hex").and_then(|h| (0..h.len()).step_by(2).map(|i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok()).collect::<Option<Vec<u8>>>()) {
        Some(bytes) => String::from_utf8(bytes).ok()?,
        None => unescape(tag(ssid_block, "name")?),
    };
    let auth = tag(xml, "authentication").unwrap_or("open");
    let enc = tag(xml, "encryption").unwrap_or("none");
    let security = match (auth, enc) {
        ("open", "none") => "none",
        (_, "WEP") => "wep",
        ("WPA2PSK" | "WPAPSK" | "WPA3SAE", _) => "wpa",
        _ => return None, // enterprise
    };
    let password = tag(xml, "keyMaterial").map(unescape).unwrap_or_default();
    let hidden = tag(xml, "nonBroadcast") == Some("true");
    Some(Saved { wifi: WifiDto { ssid, security: security.into(), hidden }, password })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_profiles_round_trip() {
        let w = WifiDto { ssid: "Café <5G>".into(), security: "wpa".into(), hidden: true };
        let xml = windows_profile(&w, "p&ss\"word");
        assert!(xml.contains("<hex>436166C3A9203C35473E</hex>"), "{xml}");
        let s = parse_windows_profile(&xml).unwrap();
        assert_eq!((s.wifi, s.password.as_str()), (w, "p&ss\"word"));
        let open = WifiDto { ssid: "Lib".into(), security: "none".into(), hidden: false };
        let s = parse_windows_profile(&windows_profile(&open, "")).unwrap();
        assert_eq!((s.wifi.security.as_str(), s.password.as_str()), ("none", ""));
    }

    #[test]
    fn enterprise_profiles_are_skipped() {
        let xml = "<SSID><name>Work</name></SSID><authentication>WPA2</authentication><encryption>AES</encryption>";
        assert!(parse_windows_profile(xml).is_none());
    }

    #[test]
    fn nmcli_terse_lines_keep_escaped_colons() {
        assert_eq!(split_terse(r"Home\:5G:802-11-wireless"), ("Home:5G".into(), "802-11-wireless".into()));
    }
}
