use crate::models::*;
use crate::transport::{call, Error};
use crate::{paths, IpcReq};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::PathBuf;

/// A typed handle on one `hushd`.
#[derive(Debug, Clone)]
pub struct Client {
    path: PathBuf,
}

fn decode<T: DeserializeOwned>(v: Value) -> Result<T, Error> {
    serde_json::from_value(v).map_err(|e| Error::msg(format!("unexpected reply from hushd: {e}")))
}

impl Client {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The daemon of the current user (`$HUSH_HOME` or the default data directory).
    pub fn default_for_user() -> Self {
        Self::new(paths::socket_path(&paths::default_data_dir()))
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub async fn raw(&self, req: IpcReq) -> Result<Value, Error> {
        call(&self.path, &req).await
    }

    /// Send a request; if hushd is locked, ask it to unlock (it asks the person to confirm, showing `reason`)
    /// and send the request once more.
    pub async fn raw_unlocking(&self, req: IpcReq, reason: &str) -> Result<Value, Error> {
        let body = serde_json::to_value(&req).map_err(|e| Error::msg(e.to_string()))?;
        match self.raw(req).await {
            Err(e) if e.is_locked() => {
                self.unlock(reason).await?;
                let again: IpcReq = serde_json::from_value(body).map_err(|e| Error::msg(e.to_string()))?;
                self.raw(again).await
            }
            r => r,
        }
    }

    /// Unlock hushd: it asks the person at the computer to confirm (Touch ID or the login password on macOS).
    pub async fn unlock(&self, reason: &str) -> Result<(), Error> {
        self.raw(IpcReq::Unlock { reason: Some(reason.to_owned()) }).await.map(drop)
    }

    pub async fn lock(&self) -> Result<(), Error> {
        self.raw(IpcReq::Lock).await.map(drop)
    }

    pub async fn is_up(&self) -> bool {
        self.status().await.is_ok()
    }

    pub async fn status(&self) -> Result<Status, Error> {
        decode(self.raw(IpcReq::Status).await?)
    }

    pub async fn clips(&self, limit: usize) -> Result<Vec<ClipSummary>, Error> {
        decode(self.raw(IpcReq::ClipList { limit }).await?)
    }

    pub async fn entries(&self) -> Result<Vec<EntrySummary>, Error> {
        decode(self.raw(IpcReq::VaultList).await?)
    }

    /// Fetch a login with its password. Call only at the moment the user chooses it.
    pub async fn credential(&self, id: &str) -> Result<Credential, Error> {
        decode(self.raw_unlocking(IpcReq::VaultGet { query: id.to_owned() }, "show a password").await?)
    }

    pub async fn clip_content(&self, id: &str) -> Result<ClipContent, Error> {
        self.clip_get(Some(id.to_owned()), None, false).await
    }

    /// The newest clip, optionally skipping ones copied on this device.
    pub async fn newest_clip(&self, remote_only: bool) -> Result<ClipContent, Error> {
        self.clip_get(None, Some(0), remote_only).await
    }

    async fn clip_get(&self, id: Option<String>, index: Option<usize>, remote_only: bool) -> Result<ClipContent, Error> {
        let v = self.raw(IpcReq::ClipGet { id, index, remote_only, copy: false }).await?;
        let data = B64.decode(v["data"].as_str().unwrap_or("")).map_err(|_| Error::msg("bad content encoding from hushd"))?;
        Ok(ClipContent {
            id: v["id"].as_str().unwrap_or("").to_owned(),
            mime: v["mime"].as_str().unwrap_or("application/octet-stream").to_owned(),
            name: v["name"].as_str().map(str::to_owned),
            data,
        })
    }

    pub async fn pending(&self) -> Result<Vec<PendingJoin>, Error> {
        decode(self.raw(IpcReq::Pending).await?)
    }

    pub async fn peers(&self) -> Result<Vec<Peer>, Error> {
        decode(self.raw(IpcReq::Peers).await?)
    }

    /// On the joining device: the approving device shows the same code (true), or not (false, stops the join).
    pub async fn join_confirm(&self, same_code: bool) -> Result<(), Error> {
        self.raw(IpcReq::JoinConfirm { same_code }).await.map(drop)
    }

    pub async fn approve(&self, code: &str) -> Result<(), Error> {
        self.raw(IpcReq::Approve { code: code.to_owned() }).await.map(drop)
    }

    pub async fn deny(&self, code: &str) -> Result<(), Error> {
        self.raw(IpcReq::Deny { code: code.to_owned() }).await.map(drop)
    }

    pub async fn set_paused(&self, paused: bool) -> Result<(), Error> {
        self.raw(IpcReq::Pause { paused }).await.map(drop)
    }

    /// Write a backup only the recovery phrase opens: to `path`, or into the backup folder. Returns where.
    pub async fn backup_now(&self, path: Option<&str>) -> Result<String, Error> {
        let v = self.raw(IpcReq::BackupNow { path: path.map(str::to_owned) }).await?;
        Ok(v["path"].as_str().unwrap_or_default().to_owned())
    }

    /// Choose the folder for automatic backups, or `None` to turn them off.
    pub async fn set_backup_dir(&self, path: Option<&str>) -> Result<(), Error> {
        self.raw(IpcReq::BackupDir { path: path.map(str::to_owned) }).await.map(drop)
    }

    /// Bring back the passwords in a backup file with the recovery phrase. Returns how many came back.
    pub async fn restore_backup(&self, phrase: &str, data: &[u8]) -> Result<u64, Error> {
        use base64::Engine;
        let v = self.raw(IpcReq::RestoreBackup { phrase: phrase.to_owned(), data: base64::engine::general_purpose::STANDARD.encode(data) }).await?;
        Ok(v["restored"].as_u64().unwrap_or(0))
    }

    /// Announce text clips with a preview of their first characters (off by default).
    /// Keep clips for `keep_ms` and at most `keep_count` of them (0: no limit).
    pub async fn set_clip_keep(&self, keep_ms: u64, keep_count: u32) -> Result<(), Error> {
        self.raw(IpcReq::ClipKeep { keep_ms, keep_count }).await.map(drop)
    }

    pub async fn set_previews(&self, on: bool) -> Result<(), Error> {
        self.raw(IpcReq::Previews { on }).await.map(drop)
    }

    /// Have hushd put a password or code on the clipboard: marked so it is never recorded as a clip, and cleared
    /// after `clear_after` unless something else was copied meanwhile.
    pub async fn copy_secret(&self, text: &str, clear_after: std::time::Duration) -> Result<(), Error> {
        self.raw(IpcReq::ClipboardSecret { text: text.to_owned(), clear_after_secs: Some(clear_after.as_secs()) }).await.map(drop)
    }

    // ---- identity and devices ----------------------------------------------------------------

    /// Create a new identity on this device. Returns the 24 recovery words: shown once, never stored.
    pub async fn init(&self) -> Result<String, Error> { self.init_named(None).await }

    /// The same, with the identity's name: the one other devices see when they join.
    pub async fn init_named(&self, name: Option<&str>) -> Result<String, Error> {
        let v = self.raw(IpcReq::Init { name: name.map(str::to_owned) }).await?;
        v["phrase"].as_str().map(str::to_owned).ok_or_else(|| Error::msg("hushd did not return a recovery phrase"))
    }

    /// Rebuild the identity from its recovery phrase on a fresh device.
    pub async fn restore(&self, phrase: &str) -> Result<(), Error> {
        self.raw(IpcReq::Restore { phrase: phrase.to_owned(), name: None }).await.map(drop)
    }

    /// Rename the identity; the new name reaches the other devices when they next connect.
    pub async fn set_identity_name(&self, name: &str) -> Result<(), Error> {
        self.raw(IpcReq::SetIdentityName { name: name.to_owned() }).await.map(drop)
    }

    /// A login's current one-time code.
    pub async fn vault_code(&self, query: &str) -> Result<crate::models::OtpCode, Error> {
        let v = self.raw_unlocking(IpcReq::VaultCode { query: query.to_owned() }, "show a one-time code").await?;
        serde_json::from_value(v).map_err(|e| Error::msg(e.to_string()))
    }

    /// A Wi-Fi entry's network, password and join QR code.
    pub async fn vault_wifi(&self, query: &str) -> Result<crate::models::WifiShare, Error> {
        let v = self.raw_unlocking(IpcReq::VaultWifi { query: query.to_owned() }, "share a Wi-Fi password").await?;
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
        Ok(crate::models::WifiShare {
            id: s("id"),
            ssid: s("ssid"),
            security: s("security"),
            hidden: v["hidden"].as_bool().unwrap_or(false),
            password: s("password"),
            qr: s("qr"),
            qr_size: v["qr_size"].as_u64().unwrap_or(0) as usize,
            qr_modules: v["qr_modules"].as_str().unwrap_or_default().bytes().map(|b| b == b'1').collect(),
        })
    }

    pub async fn devices(&self) -> Result<Vec<Device>, Error> {
        decode(self.raw(IpcReq::Devices).await?)
    }

    /// Remove a device by name or key prefix: it is revoked and the vault key rotates.
    pub async fn remove_device(&self, target: &str) -> Result<(), Error> {
        self.raw(IpcReq::DeviceRemove { target: target.to_owned(), phrase: None }).await.map(drop)
    }

    /// Remove a device with a removal the recovery phrase signs: settles two devices that removed each other (H1).
    pub async fn remove_device_with_phrase(&self, target: &str, phrase: &str) -> Result<(), Error> {
        self.raw(IpcReq::DeviceRemove { target: target.to_owned(), phrase: Some(phrase.to_owned()) }).await.map(drop)
    }

    pub async fn discovered(&self) -> Result<Vec<Discovered>, Error> {
        decode(self.raw(IpcReq::Discovered).await?)
    }

    /// Ask a device to let this one join (`target` is an address or a discovered device's name/key prefix).
    /// Returns the code both screens must show; approval happens on the other device.
    pub async fn join(&self, target: &str) -> Result<String, Error> {
        let v = self.raw(IpcReq::Join { target: target.to_owned() }).await?;
        v["code"].as_str().map(str::to_owned).ok_or_else(|| Error::msg("hushd did not return a join code"))
    }

    // ---- vault ------------------------------------------------------------------------------

    pub async fn vault_add(&self, entry: crate::EntryDto) -> Result<String, Error> {
        let v = self.raw(IpcReq::VaultAdd { entry }).await?;
        Ok(v["id"].as_str().unwrap_or("").to_owned())
    }

    /// Replace the entry matched by `query` (an id).
    pub async fn vault_update(&self, query: &str, entry: crate::EntryDto) -> Result<(), Error> {
        self.raw(IpcReq::VaultUpdate { query: query.to_owned(), entry }).await.map(drop)
    }

    pub async fn vault_remove(&self, query: &str) -> Result<(), Error> {
        self.raw_unlocking(IpcReq::VaultRm { query: query.to_owned() }, "delete a password").await.map(drop)
    }

    /// Import an Apple Passwords (or compatible) CSV. Returns how many entries were added.
    pub async fn import_csv(&self, csv: &[u8]) -> Result<usize, Error> {
        let v = self.raw(IpcReq::VaultImportCsv { data: B64.encode(csv) }).await?;
        Ok(v["imported"].as_u64().unwrap_or(0) as usize)
    }

    /// A passphrase-encrypted backup of every password.
    pub async fn export_backup(&self, passphrase: &str) -> Result<Vec<u8>, Error> {
        let v = self.raw(IpcReq::VaultExport { passphrase: passphrase.to_owned() }).await?;
        B64.decode(v["data"].as_str().unwrap_or("")).map_err(|_| Error::msg("bad backup encoding from hushd"))
    }

    pub async fn import_backup(&self, backup: &[u8], passphrase: &str) -> Result<usize, Error> {
        let v = self.raw(IpcReq::VaultImportEncrypted { data: B64.encode(backup), passphrase: passphrase.to_owned() }).await?;
        Ok(v["imported"].as_u64().unwrap_or(0) as usize)
    }

    // ---- clips ------------------------------------------------------------------------------

    /// Send something to the other devices. `concealed` makes it a short-lived secret with no preview.
    pub async fn send_clip(&self, data: &[u8], mime: &str, name: Option<&str>, concealed: bool) -> Result<String, Error> {
        let v = self
            .raw(IpcReq::ClipSend { data: B64.encode(data), mime: mime.to_owned(), name: name.map(str::to_owned), concealed })
            .await?;
        Ok(v["id"].as_str().unwrap_or("").to_owned())
    }

    pub async fn pin_clip(&self, id: &str, pinned: bool) -> Result<(), Error> {
        self.raw(IpcReq::ClipPin { id: id.to_owned(), pinned }).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_what_the_daemon_sends() {
        let s: Status = decode(json!({
            "device_name": "MacBook Pro", "device_key": "ab", "initialized": true, "net_id": "n1", "listen": "0.0.0.0:4433",
            "devices": 3, "connected": 2, "joining_code": null, "pending_joins": 1, "revoked": false, "paused": true, "key_epoch": 2
        }))
        .unwrap();
        assert!(s.initialized && s.paused && s.connected == 2 && s.key_epoch == Some(2));

        // Older daemon: fields added later are simply absent.
        let old: Status = decode(json!({"device_name": "x", "initialized": false})).unwrap();
        assert!(!old.paused && old.net_id.is_none());

        let clips: Vec<ClipSummary> = decode(json!([
            {"id":"a1","origin":"o","origin_name":"iPad","created_ms":5,"mime":"image/png","size":42,"name":"shot.png","secret":false,
             "snippet":null,"cached":false,"pinned":false,"online":true},
            {"id":"a2","origin":"o","origin_name":"Pixel 9","created_ms":4,"mime":"text/plain","size":3,"snippet":"hey","cached":true,"pinned":true,"online":false}
        ]))
        .unwrap();
        assert_eq!(clips[0].name.as_deref(), Some("shot.png"));
        assert_eq!(clips[1].name, None, "name is optional for older daemons");
        assert!(!clips[1].secret);
    }

    #[test]
    fn secrets_never_appear_in_debug_output() {
        let c = Credential { id: "i".into(), title: "T".into(), url: "u".into(), username: "me".into(), password: "hunter2".into(), notes: String::new(), otp: "otpauth://totp/x?secret=SECRETSECRET".into(), wifi: None, fields: vec![] };
        assert!(!format!("{c:?}").contains("hunter2") && !format!("{c:?}").contains("SECRETSECRET"));
        let e = crate::EntryDto { title: "T".into(), url: "u".into(), username: "me".into(), password: "hunter2".into(), notes: String::new(), otp: "SECRETSECRET".into(), wifi: None, fields: None };
        assert!(!format!("{e:?}").contains("hunter2") && !format!("{e:?}").contains("SECRETSECRET"));
        let r = format!("{:?}", IpcReq::VaultAdd { entry: e });
        assert!(!r.contains("hunter2"));
        assert_eq!(r, "IpcReq::vault_add");
        for req in [
            IpcReq::Restore { phrase: "abandon ability able".into(), name: None },
            IpcReq::VaultExport { passphrase: "correct horse".into() },
            IpcReq::ClipboardSecret { text: "hunter2".into(), clear_after_secs: None },
            IpcReq::RestoreBackup { phrase: "abandon ability able".into(), data: "AA==".into() },
            IpcReq::DeviceRemove { target: "iPad".into(), phrase: Some("abandon ability able".into()) },
        ] {
            let d = format!("{req:?}");
            assert!(!d.contains("abandon") && !d.contains("horse") && !d.contains("hunter2"), "{d}");
        }
    }

    #[test]
    fn the_secret_and_preview_requests_have_the_wire_shape_the_daemon_expects() {
        assert_eq!(serde_json::to_value(IpcReq::Previews { on: true }).unwrap(), json!({"cmd":"previews","on":true}));
        assert_eq!(
            serde_json::to_value(IpcReq::ClipboardSecret { text: "x".into(), clear_after_secs: Some(30) }).unwrap(),
            json!({"cmd":"clipboard_secret","text":"x","clear_after_secs":30})
        );
    }

    #[test]
    fn requests_have_the_wire_shape_the_daemon_expects() {
        let v = serde_json::to_value(IpcReq::ClipGet { id: None, index: Some(0), remote_only: true, copy: false }).unwrap();
        assert_eq!(v, json!({"cmd":"clip_get","id":null,"index":0,"remote_only":true,"copy":false}));
        assert_eq!(serde_json::to_value(IpcReq::Status).unwrap(), json!({"cmd":"status"}));
        assert_eq!(serde_json::to_value(IpcReq::Pause { paused: true }).unwrap(), json!({"cmd":"pause","paused":true}));
    }

    #[test]
    fn the_management_requests_have_the_wire_shape_the_daemon_expects() {
        let v = |r: IpcReq| serde_json::to_value(r).unwrap();
        assert_eq!(v(IpcReq::Init { name: Some("Alex".into()) }), json!({"cmd":"init","name":"Alex"}));
        assert_eq!(v(IpcReq::Restore { phrase: "a b".into(), name: None }), json!({"cmd":"restore","phrase":"a b","name":null}));
        assert_eq!(v(IpcReq::Join { target: "10.0.0.2:4433".into() }), json!({"cmd":"join","target":"10.0.0.2:4433"}));
        assert_eq!(v(IpcReq::DeviceRemove { target: "iPad".into(), phrase: None }), json!({"cmd":"device_remove","target":"iPad"}));
        assert_eq!(v(IpcReq::VaultRm { query: "ab".into() }), json!({"cmd":"vault_rm","query":"ab"}));
        let e = crate::EntryDto { title: "T".into(), url: "u".into(), username: "me".into(), password: "pw".into(), notes: "n".into(), otp: String::new(), wifi: None, fields: None };
        assert_eq!(
            v(IpcReq::VaultUpdate { query: "ab".into(), entry: e }),
            json!({"cmd":"vault_update","query":"ab","entry":{"title":"T","url":"u","username":"me","password":"pw","notes":"n","otp":""}})
        );
        assert_eq!(
            v(IpcReq::VaultImportEncrypted { data: "AA==".into(), passphrase: "x".into() }),
            json!({"cmd":"vault_import_encrypted","data":"AA==","passphrase":"x"})
        );
        assert_eq!(serde_json::to_value(IpcReq::BackupNow { path: None }).unwrap(), json!({"cmd":"backup_now","path":null}));
        assert_eq!(serde_json::to_value(IpcReq::BackupDir { path: Some("/x".into()) }).unwrap(), json!({"cmd":"backup_dir","path":"/x"}));
        assert_eq!(
            serde_json::to_value(IpcReq::RestoreBackup { phrase: "w".into(), data: "AA==".into() }).unwrap(),
            json!({"cmd":"restore_backup","phrase":"w","data":"AA=="})
        );
    }

    #[test]
    fn decodes_devices_and_discovered_devices() {
        let d: Vec<Device> = decode(json!([
            {"name":"MacBook Pro","key":"19d00a02","issued_ms":5,"this":true},
            {"name":"iPad","key":"7c0e4b9a","issued_ms":9,"this":false}
        ]))
        .unwrap();
        assert!(d[0].this && !d[1].this);
        let f: Vec<Discovered> = decode(json!([
            {"name":"MacBook Pro","key":"aa","net":"n1","addrs":["192.168.1.2:4433"],"ours":false},
            {"name":"New phone","key":"bb","net":"","addrs":[]}
        ]))
        .unwrap();
        assert_eq!(f[0].addrs, vec!["192.168.1.2:4433".to_owned()]);
        assert!(f[1].net.is_empty() && !f[1].ours, "older daemons omit `ours`");
    }
}
