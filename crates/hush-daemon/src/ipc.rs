//! Local control channel between `hush` (CLI/UIs) and `hushd`: one JSON request and one JSON reply
//! per line over a Unix socket in the data directory (mode 0600, directory 0700).
//!
//! The request/response types and the client live in `hush-client` and are re-exported here.

use crate::daemon::Daemon;
use crate::error::{Error, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use hush_vault::Entry;
use serde_json::{json, Value};
use std::path::Path;

pub use hush_client::{call, EntryDto, IpcReq, IpcResp};

/// The one-time-code setup arrives as typed (a link or a bare secret) and is stored in canonical form.
/// A Wi-Fi network is checked the way joining it would be (name length, password rules).
/// `existing` is the entry being updated: a request without `fields` (an app from before they existed) keeps its fields.
fn entry_from_dto(e: EntryDto, existing: Option<&Entry>) -> Result<Entry> {
    let fields = match &e.fields {
        Some(f) => hush_vault::normalise_fields(
            f.iter().map(|f| hush_vault::Field { label: f.label.clone(), value: f.value.clone(), secret: f.secret }).collect(),
        )
        .map_err(Error::msg)?,
        None => existing.map(|x| x.fields.clone()).unwrap_or_default(),
    };
    if let Some(w) = &e.wifi {
        let security = hush_vault::wifi::Security::parse(&w.security).ok_or_else(|| Error::msg(format!("unknown Wi-Fi security '{}'", w.security)))?;
        let wifi = hush_vault::wifi::Wifi { ssid: w.ssid.trim().to_owned(), security, hidden: w.hidden };
        hush_vault::wifi::validate(&wifi, &e.password).map_err(Error::msg)?;
        let title = if e.title.trim().is_empty() { wifi.ssid.clone() } else { e.title.trim().to_owned() };
        return Ok(Entry { title, url: String::new(), username: String::new(), password: e.password.clone(), notes: e.notes.clone(), otp: String::new(), wifi: Some(wifi), fields });
    }
    let otp = hush_vault::totp::normalise(&e.otp, &e.title, &e.username).map_err(|err| Error::msg(err.to_string()))?;
    Ok(Entry { title: e.title.clone(), url: e.url.clone(), username: e.username.clone(), password: e.password.clone(), notes: e.notes.clone(), otp, wifi: None, fields })
}

fn fields_json(fields: &[hush_vault::Field]) -> Value {
    Value::Array(fields.iter().map(|f| json!({ "label": f.label, "value": f.value, "secret": f.secret })).collect())
}

fn wifi_json(w: &Option<hush_vault::wifi::Wifi>) -> Value {
    match w {
        Some(w) => json!({ "ssid": w.ssid, "security": w.security.as_str(), "hidden": w.hidden }),
        None => Value::Null,
    }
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
    if req.needs_unlock() {
        d.require_unlocked()?;
    }
    Ok(match req {
        Unlock { reason } => {
            d.unlock(reason.as_deref().unwrap_or("")).await?;
            json!({})
        }
        Lock => {
            d.lock();
            json!({})
        }
        Status => serde_json::to_value(d.status()).unwrap(),
        Init { name } => json!({ "phrase": d.init_named(name.as_deref().unwrap_or(""))? }),
        SetIdentityName { name } => {
            d.set_identity_name(&name)?;
            json!({})
        }
        Restore { phrase, name } => {
            d.restore_named(&phrase, name.as_deref().unwrap_or(""))?;
            json!({})
        }
        Devices => json!(d.devices()?.iter().map(|c| json!({"name": c.name, "key": hex::encode(c.device), "issued_ms": c.issued_at_ms, "this": c.device == d.device_key()})).collect::<Vec<_>>()),
        DeviceRemove { target, phrase } => {
            let t = target.to_lowercase();
            let certs = if phrase.is_some() { d.all_devices() } else { d.devices()? };
            let m: Vec<_> = certs.iter().filter(|c| c.name.to_lowercase() == t || hex::encode(c.device).starts_with(&t)).collect();
            match m.len() {
                0 => return Err(Error::msg(format!("no device matches '{target}'"))),
                1 => match &phrase {
                    Some(p) => d.remove_device_with_phrase(p, &m[0].device).await?,
                    None => {
                        d.confirm(&format!("remove “{}” from your Hush network", m[0].name)).await?;
                        d.remove_device(&m[0].device).await?
                    }
                },
                _ => return Err(Error::msg("several devices match; use the key prefix from `hush devices`")),
            }
            json!({})
        }
        Peers => json!(d.peers().into_iter().map(|(name, key, connected, addrs)| json!({"name": name, "key": key, "connected": connected, "addrs": addrs.iter().map(|a| a.to_string()).collect::<Vec<_>>()})).collect::<Vec<_>>()),
        Discovered => json!(d.discovered().into_iter().map(|x| json!({"name": x.name, "identity_name": x.identity_name, "key": x.key, "net": x.net, "addrs": x.addrs.iter().map(|a| a.to_string()).collect::<Vec<_>>(), "ours": x.ours})).collect::<Vec<_>>()),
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
        JoinConfirm { same_code } => {
            d.join_confirm(same_code)?;
            json!({})
        }
        Pending => json!(d.pending().into_iter().map(|(code, name, key)| json!({"code": code, "name": name, "key": key})).collect::<Vec<_>>()),
        Approve { code } => {
            // The person confirms this approval itself, named and with its code (M14).
            let digits = |s: &str| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
            let name = d.pending().into_iter().find(|(c, _, _)| digits(c) == digits(&code)).map(|(_, n, _)| n).ok_or_else(|| Error::msg("no pending join with that code"))?;
            d.confirm(&format!("approve “{name}” ({code}) joining your Hush network")).await?;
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
        SameSite { urls, service } => json!(urls.iter().map(|u| hush_vault::site::same_site(u, &service)).collect::<Vec<_>>()),
        ClipKeep { keep_ms, keep_count } => {
            d.set_clip_keep(keep_ms, keep_count)?;
            json!({ "clip_keep_ms": keep_ms, "clip_keep_count": keep_count })
        }
        Previews { on } => {
            d.set_previews(on)?;
            json!({ "previews": on })
        }
        ClipboardSecret { text, clear_after_secs } => {
            let secs = clear_after_secs.unwrap_or(30).clamp(1, 300);
            crate::clipboard::set_secret(&text, std::time::Duration::from_secs(secs)).map_err(Error::msg)?;
            json!({ "clears_after_secs": secs })
        }
        VaultList => json!(d.vault_list()?),
        VaultGet { query } => {
            let id = resolve_entry(d, &query)?;
            let e = d.vault_get(&id)?.ok_or_else(|| Error::msg("entry vanished"))?;
            json!({ "id": hex::encode(id), "title": e.title, "url": e.url, "username": e.username, "password": e.password, "notes": e.notes, "otp": e.otp, "wifi": wifi_json(&e.wifi), "fields": fields_json(&e.fields) })
        }
        WifiParse { text } => {
            let (w, password) = hush_vault::wifi::parse_qr(&text).ok_or_else(|| Error::msg("not a Wi-Fi QR code"))?;
            json!({ "ssid": w.ssid, "security": w.security.as_str(), "hidden": w.hidden, "password": password })
        }
        VaultWifi { query } => {
            let id = resolve_entry(d, &query)?;
            let e = d.vault_get(&id)?.ok_or_else(|| Error::msg("entry vanished"))?;
            let w = e.wifi.as_ref().ok_or_else(|| Error::msg(format!("'{}' is not a Wi-Fi network", e.title)))?;
            let qr = hush_vault::wifi::qr_payload(w, &e.password);
            let (size, modules) = hush_vault::wifi::qr_modules(&qr).ok_or_else(|| Error::msg("too long for a QR code"))?;
            let bits: String = modules.iter().map(|&m| if m { '1' } else { '0' }).collect();
            json!({ "id": hex::encode(id), "ssid": w.ssid, "security": w.security.as_str(), "hidden": w.hidden, "password": e.password, "qr": qr, "qr_size": size, "qr_modules": bits })
        }
        VaultCode { query } => {
            let id = resolve_entry(d, &query)?;
            let c = d.vault_code(&id)?;
            json!({ "id": hex::encode(id), "code": c.code, "period": c.period, "remaining": c.remaining })
        }
        VaultAdd { entry } => json!({ "id": hex::encode(d.vault_put(None, &entry_from_dto(entry, None)?)?) }),
        VaultUpdate { query, entry } => {
            let id = resolve_entry(d, &query)?;
            let existing = d.vault_get(&id)?;
            d.vault_put(Some(id), &entry_from_dto(entry, existing.as_ref())?)?;
            json!({ "id": hex::encode(id) })
        }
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
        VaultExport { passphrase } => {
            hush_vault::check_passphrase(&passphrase)?;
            d.confirm("export every password to a file").await?;
            json!({ "data": B64.encode(hush_vault::export_encrypted(&d.vault_all()?, &passphrase)?) })
        }
        VaultImportEncrypted { data, passphrase } => {
            let entries = hush_vault::import_encrypted(&B64.decode(data).map_err(|_| Error::msg("bad base64"))?, &passphrase)?;
            let n = entries.len();
            for e in &entries {
                d.vault_put(None, e)?;
            }
            json!({ "imported": n })
        }
        BackupNow { path } => {
            let p = match path {
                Some(p) => {
                    let p = std::path::PathBuf::from(p);
                    d.backup_to(&p)?;
                    p
                }
                None => d.backup_now()?,
            };
            json!({ "path": p.display().to_string() })
        }
        BackupData => json!({ "data": B64.encode(d.backup_bytes()?) }),
        BackupDir { path } => {
            d.set_backup_dir(path.as_deref().map(std::path::Path::new))?;
            json!({})
        }
        RestoreBackup { phrase, data } => {
            let bytes = B64.decode(data).map_err(|_| Error::msg("bad base64"))?;
            json!({ "restored": d.restore_backup(&phrase, &bytes)? })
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
async fn serve_stream<S>(d: Daemon, stream: S, peer: Option<u32>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = tokio::io::split(stream);
    let mut lines = BufReader::new(r).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let resp = match serde_json::from_str::<IpcReq>(&line) {
            Ok(req) => match {
                crate::presence::set_requester(peer);
                handle(&d, req).await
            } {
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

/// Unix: a socket in the data directory (mode 0600, directory 0700).
#[cfg(unix)]
pub async fn serve(d: Daemon, path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    let _ = std::fs::remove_file(path);
    // Bound inside the owner-only data folder, made 0600, then moved into place, so the socket is never reachable by
    // others, even briefly. A socket elsewhere (`--extra-socket`) leaves its folder's permissions alone.
    let staging = d.data_dir().join(format!(".sock-{}", std::process::id()));
    let _ = std::fs::remove_file(&staging);
    let listener = match UnixListener::bind(&staging) {
        Ok(l) => {
            std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o600))?;
            if std::fs::rename(&staging, path).is_ok() {
                l
            } else {
                // Another file system: bind in place instead.
                drop(l);
                let _ = std::fs::remove_file(&staging);
                let l = UnixListener::bind(path)?;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
                l
            }
        }
        Err(_) => {
            let l = UnixListener::bind(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
            l
        }
    };
    loop {
        let (stream, _) = listener.accept().await?;
        let peer = stream.peer_cred().ok().and_then(|c| c.pid()).and_then(|p| u32::try_from(p).ok());
        tokio::spawn(serve_stream(d.clone(), stream, peer));
    }
}

/// Windows: a named pipe (`\\.\pipe\hush-<hash of data dir>`). Pipes are per-user by default ACL of
/// the creating account; `reject_remote_clients` keeps them off the network.
#[cfg(windows)]
pub async fn serve(d: Daemon, path: &Path) -> Result<()> {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = path.to_string_lossy().into_owned();
    // Owner-only: this user is the owner, and the DACL lets nobody else open it (M8). Clients check the owner (M24).
    let mut sec = hush_client::winsec::OwnerOnly::new()?;
    fn create(sec: &mut hush_client::winsec::OwnerOnly, name: &str, first: bool) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
        let attrs = &mut sec.attrs as *mut _ as *mut std::ffi::c_void;
        // SAFETY: the attributes and the descriptor they point to live in `sec`, which outlives the call.
        unsafe { ServerOptions::new().first_pipe_instance(first).reject_remote_clients(true).create_with_security_attributes_raw(name, attrs) }
    }
    let mut server = create(&mut sec, &name, true)?;
    loop {
        server.connect().await?;
        let connected = server;
        server = create(&mut sec, &name, false)?;
        tokio::spawn(serve_stream(d.clone(), connected, None));
    }
}

#[cfg(not(any(unix, windows)))]
pub async fn serve(_d: Daemon, _path: &Path) -> Result<()> {
    Err(Error::msg("local control is not implemented on this platform"))
}
