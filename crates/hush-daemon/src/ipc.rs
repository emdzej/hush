//! Local control channel between `hush` (CLI/UIs) and `hushd`: one JSON request and one JSON reply
//! per line over a Unix socket in the data directory (mode 0600, directory 0700).
//!
//! TODO: named pipe transport for Windows.

use crate::daemon::Daemon;
use crate::error::{Error, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use hush_vault::Entry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcReq {
    Status,
    Init,
    /// Rebuild the identity from its 24-word recovery phrase on a fresh device.
    Restore { phrase: String },
    Devices,
    /// Remove a device by name or key prefix.
    DeviceRemove { target: String },
    Peers,
    Discovered,
    PeerAdd { addr: String },
    /// `target` is an address, or the name / key prefix of a discovered device.
    Join { target: String },
    Pending,
    Approve { code: String },
    Deny { code: String },
    ClipSend { data: String, mime: String, #[serde(default)] name: Option<String>, concealed: bool },
    ClipList { limit: usize },
    /// Fetch a clip's content: by id prefix, or `index` 0 = newest (optionally only other devices' clips).
    ClipGet { id: Option<String>, index: Option<usize>, remote_only: bool, copy: bool },
    ClipPin { id: String, pinned: bool },
    Pause { paused: bool },
    VaultList,
    VaultGet { query: String },
    VaultAdd { entry: EntryDto },
    VaultRm { query: String },
    VaultImportCsv { data: String },
    VaultExport { passphrase: String },
    VaultImportEncrypted { data: String, passphrase: String },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryDto {
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl From<EntryDto> for Entry {
    fn from(e: EntryDto) -> Self {
        Entry { title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), password: e.password.clone(), notes: e.notes.clone() }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IpcResp {
    pub ok: bool,
    pub data: Value,
    pub error: Option<String>,
}

fn unhex<const N: usize>(s: &str) -> Result<[u8; N]> {
    hex::decode(s).ok().and_then(|v| v.try_into().ok()).ok_or_else(|| Error::msg("bad id"))
}

fn pick<T: Clone>(items: &[(String, T)], prefix: &str, what: &str) -> Result<T> {
    let m: Vec<_> = items.iter().filter(|(id, _)| id.starts_with(prefix)).collect();
    match m.len() {
        0 => Err(Error::msg(format!("no {what} matches '{prefix}'"))),
        1 => Ok(m[0].1.clone()),
        n => Err(Error::msg(format!("'{prefix}' matches {n} {what}s; use a longer prefix"))),
    }
}

fn resolve_clip(d: &Daemon, prefix: &str) -> Result<hush_store::ClipId> {
    let all: Vec<_> = d.clip_list(1000)?.into_iter().map(|c| (c.id.clone(), c.id)).collect();
    unhex(&pick(&all, prefix, "clip")?)
}

/// Match a vault entry by id prefix, or by title/url/username substring when that is unique.
fn resolve_entry(d: &Daemon, q: &str) -> Result<hush_core::oplog::EntryId> {
    let list = d.vault_list()?;
    if let Ok(id) = pick(&list.iter().map(|e| (e.id.clone(), e.id.clone())).collect::<Vec<_>>(), q, "entry") {
        return unhex(&id);
    }
    let ql = q.to_lowercase();
    let m: Vec<_> = list
        .iter()
        .filter(|e| e.title.to_lowercase().contains(&ql) || e.url.to_lowercase().contains(&ql) || e.username.to_lowercase().contains(&ql))
        .collect();
    match m.len() {
        0 => Err(Error::msg(format!("no entry matches '{q}'"))),
        1 => unhex(&m[0].id),
        _ => Err(Error::msg(format!(
            "'{q}' matches several entries: {}",
            m.iter().map(|e| format!("{} ({})", e.title, &e.id[..6])).collect::<Vec<_>>().join(", ")
        ))),
    }
}

pub async fn handle(d: &Daemon, req: IpcReq) -> Result<Value> {
    use IpcReq::*;
    Ok(match req {
        Status => serde_json::to_value(d.status()).unwrap(),
        Init => json!({ "phrase": d.init()? }),
        Restore { phrase } => {
            d.restore(&phrase)?;
            json!({})
        }
        Devices => json!(d.devices()?.iter().map(|c| json!({"name": c.name, "key": hex::encode(c.device), "issued_ms": c.issued_at_ms, "this": c.device == d.device_key()})).collect::<Vec<_>>()),
        DeviceRemove { target } => {
            let t = target.to_lowercase();
            let certs = d.devices()?;
            let m: Vec<_> = certs.iter().filter(|c| c.name.to_lowercase() == t || hex::encode(c.device).starts_with(&t)).collect();
            match m.len() {
                0 => return Err(Error::msg(format!("no device matches '{target}'"))),
                1 => d.remove_device(&m[0].device).await?,
                _ => return Err(Error::msg("several devices match; use the key prefix from `hush devices`")),
            }
            json!({})
        }
        Peers => json!(d.peers().into_iter().map(|(name, key, connected, addrs)| json!({"name": name, "key": key, "connected": connected, "addrs": addrs.iter().map(|a| a.to_string()).collect::<Vec<_>>()})).collect::<Vec<_>>()),
        Discovered => json!(d.discovered().into_iter().map(|x| json!({"name": x.name, "key": x.key, "net": x.net, "addrs": x.addrs.iter().map(|a| a.to_string()).collect::<Vec<_>>(), "ours": d.status().net_id.as_deref() == Some(x.net.as_str())})).collect::<Vec<_>>()),
        PeerAdd { addr } => {
            d.add_peer(addr.parse().map_err(|_| Error::msg("expected host:port as an IP address and port"))?);
            json!({})
        }
        Join { target } => {
            let addrs = if let Ok(a) = target.parse() {
                vec![a]
            } else {
                let t = target.to_lowercase();
                let found: Vec<_> = d.discovered().into_iter().filter(|x| x.name.to_lowercase() == t || x.key.starts_with(&t)).collect();
                match found.len() {
                    0 => return Err(Error::msg("no discovered device matches; pass an address like 192.168.1.10:4433")),
                    1 => found[0].addrs.clone(),
                    _ => return Err(Error::msg("several devices match; use the key prefix from `hush discover`")),
                }
            };
            json!({ "code": d.join_start(addrs).await? })
        }
        Pending => json!(d.pending().into_iter().map(|(code, name, key)| json!({"code": code, "name": name, "key": key})).collect::<Vec<_>>()),
        Approve { code } => {
            d.resolve_join(&code, true)?;
            json!({})
        }
        Deny { code } => {
            d.resolve_join(&code, false)?;
            json!({})
        }
        ClipSend { data, mime, name, concealed } => {
            let bytes = B64.decode(data).map_err(|_| Error::msg("bad base64"))?;
            json!({ "id": hex::encode(d.clip_capture_named(&bytes, &mime, name, concealed)?) })
        }
        ClipList { limit } => json!(d.clip_list(limit)?),
        ClipGet { id, index, remote_only, copy } => {
            let clips = d.clip_list(1000)?;
            let me = hex::encode(d.device_key());
            let row = match (id, index) {
                (Some(p), _) => {
                    let id = resolve_clip(d, &p)?;
                    clips.into_iter().find(|c| c.id == hex::encode(id)).ok_or_else(|| Error::msg("unknown clip"))?
                }
                (None, i) => clips
                    .into_iter()
                    .filter(|c| !remote_only || c.origin != me)
                    .nth(i.unwrap_or(0))
                    .ok_or_else(|| Error::msg("no such clip"))?,
            };
            let bytes = d.clip_content(&unhex(&row.id)?).await?;
            if copy {
                crate::clipboard::set_content(&row.mime, &bytes).map_err(Error::msg)?;
            }
            json!({ "id": row.id, "mime": row.mime, "name": row.name, "data": B64.encode(&bytes) })
        }
        ClipPin { id, pinned } => {
            d.clip_pin(&resolve_clip(d, &id)?, pinned)?;
            json!({})
        }
        Pause { paused } => {
            d.inner.paused.store(paused, std::sync::atomic::Ordering::Relaxed);
            json!({ "paused": paused })
        }
        VaultList => json!(d.vault_list()?),
        VaultGet { query } => {
            let id = resolve_entry(d, &query)?;
            let e = d.vault_get(&id)?.ok_or_else(|| Error::msg("entry vanished"))?;
            json!({ "id": hex::encode(id), "title": e.title, "url": e.url, "username": e.username, "password": e.password, "notes": e.notes })
        }
        VaultAdd { entry } => json!({ "id": hex::encode(d.vault_put(None, &entry.into())?) }),
        VaultRm { query } => {
            d.vault_delete(&resolve_entry(d, &query)?)?;
            json!({})
        }
        VaultImportCsv { data } => {
            let entries = hush_vault::import_csv(&B64.decode(data).map_err(|_| Error::msg("bad base64"))?)?;
            let n = entries.len();
            for e in &entries {
                d.vault_put(None, e)?;
            }
            json!({ "imported": n })
        }
        VaultExport { passphrase } => json!({ "data": B64.encode(hush_vault::export_encrypted(&d.vault_all()?, &passphrase)?) }),
        VaultImportEncrypted { data, passphrase } => {
            let entries = hush_vault::import_encrypted(&B64.decode(data).map_err(|_| Error::msg("bad base64"))?, &passphrase)?;
            let n = entries.len();
            for e in &entries {
                d.vault_put(None, e)?;
            }
            json!({ "imported": n })
        }
        Shutdown => {
            tokio::spawn(async {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                std::process::exit(0);
            });
            json!({})
        }
    })
}

/// Serve one client: one JSON request per line in, one JSON reply per line out.
async fn serve_stream<S>(d: Daemon, stream: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = tokio::io::split(stream);
    let mut lines = BufReader::new(r).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let resp = match serde_json::from_str::<IpcReq>(&line) {
            Ok(req) => match handle(&d, req).await {
                Ok(data) => IpcResp { ok: true, data, error: None },
                Err(e) => IpcResp { ok: false, data: Value::Null, error: Some(e.to_string()) },
            },
            Err(e) => IpcResp { ok: false, data: Value::Null, error: Some(format!("bad request: {e}")) },
        };
        let mut out = serde_json::to_vec(&resp).unwrap();
        out.push(b'\n');
        if w.write_all(&out).await.is_err() {
            break;
        }
    }
}

/// Send one request over any stream and read the reply.
async fn call_stream<S>(stream: S, req: &IpcReq) -> Result<Value>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = tokio::io::split(stream);
    let mut line = serde_json::to_vec(req).unwrap();
    line.push(b'\n');
    w.write_all(&line).await?;
    let mut lines = BufReader::new(r).lines();
    let reply = lines.next_line().await?.ok_or_else(|| Error::msg("hushd closed the connection"))?;
    let resp: IpcResp = serde_json::from_str(&reply).map_err(|e| Error::msg(e.to_string()))?;
    if resp.ok {
        Ok(resp.data)
    } else {
        Err(Error::msg(resp.error.unwrap_or_else(|| "unknown error".into())))
    }
}

fn unreachable_msg(path: &Path, e: std::io::Error) -> Error {
    Error::msg(format!("cannot reach hushd at {} ({e}); is it running?", path.display()))
}

/// Unix: a socket in the data directory (mode 0600, directory 0700).
#[cfg(unix)]
pub async fn serve(d: Daemon, path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    loop {
        let (stream, _) = listener.accept().await?;
        tokio::spawn(serve_stream(d.clone(), stream));
    }
}

#[cfg(unix)]
pub async fn call(path: &Path, req: &IpcReq) -> Result<Value> {
    let stream = tokio::net::UnixStream::connect(path).await.map_err(|e| unreachable_msg(path, e))?;
    call_stream(stream, req).await
}

/// Windows: a named pipe (`\\.\pipe\hush-<hash of data dir>`). Pipes are per-user by default ACL of
/// the creating account; `reject_remote_clients` keeps them off the network.
#[cfg(windows)]
pub async fn serve(d: Daemon, path: &Path) -> Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = path.to_string_lossy().into_owned();
    let mut server = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name)?;
    loop {
        server.connect().await?;
        let connected = server;
        server = ServerOptions::new().reject_remote_clients(true).create(&name)?;
        tokio::spawn(serve_stream(d.clone(), connected));
    }
}

#[cfg(windows)]
pub async fn call(path: &Path, req: &IpcReq) -> Result<Value> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let name = path.to_string_lossy().into_owned();
    let client = ClientOptions::new().open(&name).map_err(|e| unreachable_msg(path, e))?;
    call_stream(client, req).await
}

#[cfg(not(any(unix, windows)))]
pub async fn serve(_d: Daemon, _path: &Path) -> Result<()> {
    Err(Error::msg("local control is not implemented on this platform"))
}

#[cfg(not(any(unix, windows)))]
pub async fn call(_path: &Path, _req: &IpcReq) -> Result<Value> {
    Err(Error::msg("local control is not implemented on this platform"))
}
