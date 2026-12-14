//! Client for hushd's local control socket: one JSON request line, one JSON reply line.
//! Protocol: `crates/hush-daemon/src/ipc.rs`. Blocking; call it from a worker thread.

use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// `$HUSH_HOME`, else `$XDG_DATA_HOME/hush`, else `~/.local/share/hush` (same as hushd).
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("HUSH_HOME") {
        return p.into();
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| ".".into());
    base.join("hush")
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Status {
    pub device_name: String,
    pub initialized: bool,
    pub devices: usize,
    pub connected: usize,
    #[serde(default)]
    pub pending_joins: usize,
    #[serde(default)]
    pub paused: bool,
    /// Text clips are announced with a preview of their first characters (off by default).
    #[serde(default)]
    pub previews: bool,
    /// How long clips are kept (ms; 0 from daemons that predate the setting) and the most kept (0: no limit).
    #[serde(default)]
    pub clip_keep_ms: u64,
    #[serde(default)]
    pub clip_keep_count: u32,
    /// Set while this device waits for another device to approve its join.
    #[serde(default)]
    pub joining_code: Option<String>,
    /// While joining: the other device approved; this one takes the grant once the code is confirmed here.
    #[serde(default)]
    pub join_granted: bool,
    /// While joining: the code was confirmed here.
    #[serde(default)]
    pub join_confirmed: bool,
    #[serde(default)]
    pub listen: String,
    #[serde(default)]
    pub revoked: bool,
    /// The name of the identity (shown to devices that join it).
    #[serde(default)]
    pub identity_name: Option<String>,
    /// Two devices removed each other; a removal signed with the recovery phrase settles it.
    #[serde(default)]
    pub removal_conflict: bool,
    /// Where hushd writes its daily backups, and when it last did.
    #[serde(default)]
    pub backup_dir: Option<String>,
    #[serde(default)]
    pub last_backup_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Device {
    pub name: String,
    pub key: String,
    #[serde(rename = "this")]
    pub is_this: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Peer {
    pub key: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Discovered {
    pub name: String,
    pub key: String,
    #[serde(default)]
    pub net: String,
    pub addrs: Vec<String>,
    /// Empty when the identity has no name.
    #[serde(default)]
    pub identity_name: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Pending {
    pub code: String,
    pub name: String,
    pub key: String,
}

/// A vault entry as sent to hushd. The password is never printed by `Debug`.
#[derive(Clone)]
pub struct NewEntry {
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
    /// One-time-code setup as typed (otpauth:// link or bare key); hushd normalises it. Empty for none.
    pub otp: String,
    /// Set for a Wi-Fi network: (name, "wpa" | "wep" | "none", hidden). The password is then the network's.
    pub wifi: Option<Wifi>,
    /// Extra labelled values. None: an update keeps the entry's fields (the Wi-Fi dialog has no field editor).
    pub fields: Option<Vec<Field>>,
}

/// One extra value of an entry under a label the user chose; a secret one is masked like a password.
/// `Debug` never prints the value.
#[derive(Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub secret: bool,
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Field").field("label", &self.label).field("secret", &self.secret).finish_non_exhaustive()
    }
}

/// A Wi-Fi network as the vault stores it.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Wifi {
    pub ssid: String,
    #[serde(default)]
    pub security: String,
    #[serde(default)]
    pub hidden: bool,
}

impl NewEntry {
    fn json(&self) -> Value {
        let mut v = json!({"title": self.title, "url": self.url, "username": self.username, "password": self.password, "notes": self.notes, "otp": self.otp});
        if let Some(w) = &self.wifi {
            v["wifi"] = json!({"ssid": w.ssid, "security": w.security, "hidden": w.hidden});
        }
        if let Some(f) = &self.fields {
            v["fields"] = Value::Array(f.iter().map(|f| json!({"label": f.label, "value": f.value, "secret": f.secret})).collect());
        }
        v
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Clip {
    pub id: String,
    pub origin_name: String,
    pub created_ms: u64,
    pub mime: String,
    pub size: u64,
    pub name: Option<String>,
    pub secret: bool,
    pub snippet: Option<String>,
    pub cached: bool,
    pub pinned: bool,
    pub online: bool,
    /// Copied on this device (hushd lists `origin`; the client compares it with the local key).
    #[serde(default)]
    pub origin: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct EntrySummary {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    #[serde(default)]
    pub has_otp: bool,
    /// A Wi-Fi network, not a login.
    #[serde(default)]
    pub wifi: bool,
    /// The labels of the entry's extra fields, in order (the values come with `vault_get`).
    #[serde(default)]
    pub fields: Vec<String>,
    /// The entry has a password (an API key may have only fields). True from a hushd that does not say.
    #[serde(default = "yes")]
    pub has_password: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub notes: String,
    /// The stored otpauth:// URI, empty for none.
    #[serde(default)]
    pub otp: String,
    #[serde(default)]
    pub wifi: Option<Wifi>,
    #[serde(default)]
    pub fields: Vec<Field>,
}

/// Without the password, notes or one-time-code setup, so a stray `{:?}` cannot print them.
impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry").field("id", &self.id).field("title", &self.title).field("url", &self.url).field("username", &self.username).finish_non_exhaustive()
    }
}

/// A Wi-Fi entry ready to join or share: `qr_modules` is `qr_size` rows of `qr_size` modules, true = dark.
#[derive(Clone, PartialEq)]
pub struct WifiShare {
    pub ssid: String,
    pub security: String,
    pub hidden: bool,
    pub password: String,
    pub qr: String,
    pub qr_size: usize,
    pub qr_modules: Vec<bool>,
}

impl std::fmt::Debug for WifiShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WifiShare").field("ssid", &self.ssid).field("security", &self.security).finish_non_exhaustive()
    }
}

/// The current one-time code of a login.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct OtpCode {
    pub id: String,
    pub code: String,
    pub period: u64,
    pub remaining: u64,
}

pub struct Content {
    pub mime: String,
    pub name: Option<String>,
    pub data: Vec<u8>,
}

#[derive(Clone)]
pub struct Client {
    sock: PathBuf,
}

impl Client {
    pub fn new() -> Self {
        Self { sock: data_dir().join("hushd.sock") }
    }
    pub fn at(sock: impl Into<PathBuf>) -> Self {
        Self { sock: sock.into() }
    }
    pub fn socket(&self) -> &std::path::Path {
        &self.sock
    }

    /// Send a request. If hushd is locked, ask it to unlock (it asks the person to confirm, through polkit) and send
    /// it once more. hushd may also ask before approving, removing or exporting, so replies can take a while.
    pub fn call(&self, req: Value) -> Result<Value, String> {
        match self.call_once(&req) {
            Err(e) if e.starts_with("locked:") => {
                let reason = match req["cmd"].as_str().unwrap_or("") {
                    "vault_code" => "show a one-time code",
                    "vault_wifi" => "share a Wi-Fi password",
                    "vault_rm" => "delete a password",
                    _ => "show a password",
                };
                self.call_once(&json!({"cmd": "unlock", "reason": reason}))?;
                self.call_once(&req)
            }
            r => r,
        }
    }

    /// One request, no unlocking: a locked hushd answers "locked: …".
    pub fn call_once(&self, req: &Value) -> Result<Value, String> {
        let mut s = UnixStream::connect(&self.sock).map_err(|e| format!("cannot reach hushd at {}: {e}", self.sock.display()))?;
        s.set_read_timeout(Some(Duration::from_secs(150))).ok();
        let mut line = req.to_string();
        line.push('\n');
        s.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        let mut reply = String::new();
        BufReader::new(s).read_line(&mut reply).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&reply).map_err(|e| format!("bad reply from hushd: {e}"))?;
        if v["ok"].as_bool() == Some(true) {
            Ok(v["data"].clone())
        } else {
            Err(v["error"].as_str().unwrap_or("hushd reported an error").to_string())
        }
    }

    fn typed<T: for<'de> Deserialize<'de>>(&self, req: Value) -> Result<T, String> {
        serde_json::from_value(self.call(req)?).map_err(|e| format!("unexpected reply: {e}"))
    }

    pub fn status(&self) -> Result<Status, String> {
        self.typed(json!({"cmd": "status"}))
    }
    pub fn clips(&self, limit: usize) -> Result<Vec<Clip>, String> {
        self.typed(json!({"cmd": "clip_list", "limit": limit}))
    }
    /// Content of a clip; hushd fetches it from the origin device if it is not cached.
    pub fn clip_content(&self, id: &str) -> Result<Content, String> {
        let v = self.call(json!({"cmd": "clip_get", "id": id, "index": null, "remote_only": false, "copy": false}))?;
        let data = base64::engine::general_purpose::STANDARD.decode(v["data"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
        Ok(Content { mime: v["mime"].as_str().unwrap_or("").into(), name: v["name"].as_str().map(Into::into), data })
    }
    /// The newest clip that came from another device.
    pub fn newest_remote(&self) -> Result<Content, String> {
        let v = self.call(json!({"cmd": "clip_get", "id": null, "index": 0, "remote_only": true, "copy": false}))?;
        let data = base64::engine::general_purpose::STANDARD.decode(v["data"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
        Ok(Content { mime: v["mime"].as_str().unwrap_or("").into(), name: v["name"].as_str().map(Into::into), data })
    }
    pub fn pin(&self, id: &str, pinned: bool) -> Result<(), String> {
        self.call(json!({"cmd": "clip_pin", "id": id, "pinned": pinned})).map(|_| ())
    }
    pub fn pause(&self, paused: bool) -> Result<(), String> {
        self.call(json!({"cmd": "pause", "paused": paused})).map(|_| ())
    }

    /// hushd puts a password or code on the clipboard, marked so no clipboard manager (its own watcher included)
    /// records it, and clears it after `secs` unless something else was copied meanwhile.
    pub fn copy_secret(&self, text: &str, secs: u64) -> Result<(), String> {
        self.call(json!({"cmd": "clipboard_secret", "text": text, "clear_after_secs": secs})).map(|_| ())
    }

    /// Keep clips for `ms` (also how long this computer's clips last everywhere) and at most `count` (0: no limit).
    pub fn set_clip_keep(&self, ms: u64, count: u32) -> Result<(), String> {
        self.call(json!({"cmd": "clip_keep", "keep_ms": ms, "keep_count": count})).map(|_| ())
    }

    pub fn set_previews(&self, on: bool) -> Result<(), String> {
        self.call(json!({"cmd": "previews", "on": on})).map(|_| ())
    }
    pub fn vault_list(&self) -> Result<Vec<EntrySummary>, String> {
        self.typed(json!({"cmd": "vault_list"}))
    }
    pub fn init(&self, name: &str) -> Result<String, String> {
        self.call(json!({"cmd": "init", "name": name}))?["phrase"].as_str().map(String::from).ok_or_else(|| "hushd did not return a recovery phrase".into())
    }
    pub fn restore(&self, phrase: &str, name: Option<&str>) -> Result<(), String> {
        self.call(json!({"cmd": "restore", "phrase": phrase, "name": name})).map(|_| ())
    }
    pub fn set_identity_name(&self, name: &str) -> Result<(), String> {
        self.call(json!({"cmd": "set_identity_name", "name": name})).map(|_| ())
    }
    pub fn devices(&self) -> Result<Vec<Device>, String> {
        self.typed(json!({"cmd": "devices"}))
    }
    pub fn peers(&self) -> Result<Vec<Peer>, String> {
        self.typed(json!({"cmd": "peers"}))
    }
    pub fn device_remove(&self, key: &str) -> Result<(), String> {
        self.call(json!({"cmd": "device_remove", "target": key})).map(|_| ())
    }
    /// A removal the recovery phrase signs: settles two devices that removed each other (H1).
    pub fn device_remove_with_phrase(&self, key: &str, phrase: &str) -> Result<(), String> {
        self.call(json!({"cmd": "device_remove", "target": key, "phrase": phrase})).map(|_| ())
    }
    /// Write a backup into the backup folder now; returns where it went.
    pub fn backup_now(&self) -> Result<String, String> {
        Ok(self.call(json!({"cmd": "backup_now", "path": null}))?["path"].as_str().unwrap_or_default().to_owned())
    }
    /// Bring back the passwords in a daily backup, opened with the recovery phrase. Returns how many came back.
    pub fn restore_backup(&self, phrase: &str, data: &[u8]) -> Result<u64, String> {
        let d = base64::engine::general_purpose::STANDARD.encode(data);
        Ok(self.call(json!({"cmd": "restore_backup", "phrase": phrase, "data": d}))?["restored"].as_u64().unwrap_or(0))
    }
    pub fn discovered(&self) -> Result<Vec<Discovered>, String> {
        self.typed(json!({"cmd": "discovered"}))
    }
    /// Returns the code to compare with the other device's screen.
    pub fn join(&self, target: &str) -> Result<String, String> {
        self.call(json!({"cmd": "join", "target": target}))?["code"].as_str().map(String::from).ok_or_else(|| "no code returned".into())
    }
    /// While joining: whether the other device shows the same code. The join finishes only after `true`.
    pub fn join_confirm(&self, same_code: bool) -> Result<(), String> {
        self.call(json!({"cmd": "join_confirm", "same_code": same_code})).map(|_| ())
    }
    pub fn pending(&self) -> Result<Vec<Pending>, String> {
        self.typed(json!({"cmd": "pending"}))
    }
    pub fn approve(&self, code: &str) -> Result<(), String> {
        self.call(json!({"cmd": "approve", "code": code})).map(|_| ())
    }
    pub fn deny(&self, code: &str) -> Result<(), String> {
        self.call(json!({"cmd": "deny", "code": code})).map(|_| ())
    }
    pub fn clip_send(&self, data: &[u8], mime: &str, name: Option<&str>) -> Result<(), String> {
        let data = base64::engine::general_purpose::STANDARD.encode(data);
        self.call(json!({"cmd": "clip_send", "data": data, "mime": mime, "name": name, "concealed": false})).map(|_| ())
    }
    pub fn vault_add(&self, e: &NewEntry) -> Result<(), String> {
        self.call(json!({"cmd": "vault_add", "entry": e.json()})).map(|_| ())
    }
    pub fn vault_update(&self, id: &str, e: &NewEntry) -> Result<(), String> {
        self.call(json!({"cmd": "vault_update", "query": id, "entry": e.json()})).map(|_| ())
    }
    pub fn vault_rm(&self, id: &str) -> Result<(), String> {
        self.call(json!({"cmd": "vault_rm", "query": id})).map(|_| ())
    }
    pub fn import_csv(&self, data: &[u8]) -> Result<u64, String> {
        let d = base64::engine::general_purpose::STANDARD.encode(data);
        Ok(self.call(json!({"cmd": "vault_import_csv", "data": d}))?["imported"].as_u64().unwrap_or(0))
    }
    pub fn export_encrypted(&self, passphrase: &str) -> Result<Vec<u8>, String> {
        let v = self.call(json!({"cmd": "vault_export", "passphrase": passphrase}))?;
        base64::engine::general_purpose::STANDARD.decode(v["data"].as_str().unwrap_or("")).map_err(|e| e.to_string())
    }
    pub fn import_encrypted(&self, data: &[u8], passphrase: &str) -> Result<u64, String> {
        let d = base64::engine::general_purpose::STANDARD.encode(data);
        Ok(self.call(json!({"cmd": "vault_import_encrypted", "data": d, "passphrase": passphrase}))?["imported"].as_u64().unwrap_or(0))
    }

    /// The password is requested only when the user chooses an entry, never to build the list.
    pub fn vault_code(&self, id: &str) -> Result<OtpCode, String> {
        self.typed(json!({"cmd": "vault_code", "query": id}))
    }
    /// The code for a display that refreshes by itself: never asks to unlock (a locked hushd just shows nothing).
    pub fn vault_code_quiet(&self, id: &str) -> Result<OtpCode, String> {
        serde_json::from_value(self.call_once(&json!({"cmd": "vault_code", "query": id}))?).map_err(|e| format!("unexpected reply: {e}"))
    }
    pub fn vault_wifi(&self, id: &str) -> Result<WifiShare, String> {
        let v = self.call(json!({"cmd": "vault_wifi", "query": id}))?;
        let t = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Ok(WifiShare {
            ssid: t("ssid"),
            security: t("security"),
            hidden: v["hidden"].as_bool().unwrap_or(false),
            password: t("password"),
            qr: t("qr"),
            qr_size: v["qr_size"].as_u64().unwrap_or(0) as usize,
            qr_modules: v["qr_modules"].as_str().unwrap_or_default().bytes().map(|b| b == b'1').collect(),
        })
    }
    pub fn vault_get(&self, id: &str) -> Result<Entry, String> {
        self.typed(json!({"cmd": "vault_get", "query": id}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// A fake hushd that answers canned replies, one line in, one line out.
    fn fake(path: &std::path::Path, replies: Vec<&'static str>) -> std::thread::JoinHandle<Vec<String>> {
        let l = UnixListener::bind(path).unwrap();
        std::thread::spawn(move || {
            let mut seen = vec![];
            for r in replies {
                let (s, _) = l.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&s).read_line(&mut line).unwrap();
                seen.push(line.trim().to_string());
                (&s).write_all(format!("{r}\n").as_bytes()).unwrap();
            }
            seen
        })
    }

    #[test]
    fn round_trip_over_a_real_socket() {
        let dir = std::env::temp_dir().join(format!("hush-gtk-ipc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("hushd.sock");
        let h = fake(
            &sock,
            vec![
                r#"{"ok":true,"data":{"device_name":"x","initialized":true,"devices":2,"connected":1,"paused":false},"error":null}"#,
                r#"{"ok":true,"data":[{"id":"ab","origin":"k","origin_name":"mac","created_ms":5,"mime":"text/plain","size":3,"name":null,"secret":false,"snippet":"hey","cached":true,"pinned":false,"online":true}],"error":null}"#,
                r#"{"ok":true,"data":{"id":"ab","mime":"text/plain","name":null,"data":"aGV5"},"error":null}"#,
                r#"{"ok":false,"data":null,"error":"no entry matches 'zz'"}"#,
            ],
        );
        let c = Client::at(&sock);
        let st = c.status().unwrap();
        assert_eq!((st.devices, st.connected), (2, 1));
        let clips = c.clips(50).unwrap();
        assert_eq!(clips[0].snippet.as_deref(), Some("hey"));
        assert_eq!(c.clip_content("ab").unwrap().data, b"hey");
        assert_eq!(c.vault_get("zz").unwrap_err(), "no entry matches 'zz'");
        let seen = h.join().unwrap();
        assert!(seen[1].contains(r#""cmd":"clip_list""#));
        assert!(seen[2].contains(r#""id":"ab""#));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_daemon_is_a_readable_error() {
        let e = Client::at("/nonexistent/hushd.sock").status().unwrap_err();
        assert!(e.contains("cannot reach hushd"), "{e}");
    }
}
