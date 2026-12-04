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
        decode(self.raw(IpcReq::VaultGet { query: id.to_owned() }).await?)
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

    pub async fn approve(&self, code: &str) -> Result<(), Error> {
        self.raw(IpcReq::Approve { code: code.to_owned() }).await.map(drop)
    }

    pub async fn deny(&self, code: &str) -> Result<(), Error> {
        self.raw(IpcReq::Deny { code: code.to_owned() }).await.map(drop)
    }

    pub async fn set_paused(&self, paused: bool) -> Result<(), Error> {
        self.raw(IpcReq::Pause { paused }).await.map(drop)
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
        let c = Credential { id: "i".into(), title: "T".into(), url: "u".into(), username: "me".into(), password: "hunter2".into(), notes: String::new(), otp: "otpauth://totp/x?secret=SECRETSECRET".into() };
        assert!(!format!("{c:?}").contains("hunter2") && !format!("{c:?}").contains("SECRETSECRET"));
        let e = crate::EntryDto { title: "T".into(), url: "u".into(), username: "me".into(), password: "hunter2".into(), notes: String::new(), otp: "SECRETSECRET".into() };
        assert!(!format!("{e:?}").contains("hunter2") && !format!("{e:?}").contains("SECRETSECRET"));
        let r = format!("{:?}", IpcReq::VaultAdd { entry: e });
        assert!(!r.contains("hunter2"));
    }

    #[test]
    fn requests_have_the_wire_shape_the_daemon_expects() {
        let v = serde_json::to_value(IpcReq::ClipGet { id: None, index: Some(0), remote_only: true, copy: false }).unwrap();
        assert_eq!(v, json!({"cmd":"clip_get","id":null,"index":0,"remote_only":true,"copy":false}));
        assert_eq!(serde_json::to_value(IpcReq::Status).unwrap(), json!({"cmd":"status"}));
        assert_eq!(serde_json::to_value(IpcReq::Pause { paused: true }).unwrap(), json!({"cmd":"pause","paused":true}));
    }
}
