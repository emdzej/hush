use crate::{IpcReq, IpcResp};
use serde_json::Value;
use std::path::Path;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Msg(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    pub fn msg(s: impl Into<String>) -> Self {
        Error::Msg(s.into())
    }

    /// hushd refused because it is locked: unlock (`Client::unlock`) and send the request again.
    pub fn is_locked(&self) -> bool {
        matches!(self, Error::Msg(m) if m.starts_with(crate::LOCKED_ERROR))
    }
}

/// Send one request over any stream and read the reply.
pub async fn call_stream<S>(stream: S, req: &IpcReq) -> Result<Value, Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (r, mut w) = tokio::io::split(stream);
    let mut line = serde_json::to_vec(req).map_err(|e| Error::msg(e.to_string()))?;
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

#[allow(dead_code)]
fn unreachable_msg(path: &Path, e: std::io::Error) -> Error {
    Error::msg(format!("cannot reach hushd at {} ({e}); is it running?", path.display()))
}

#[cfg(unix)]
pub async fn call(path: &Path, req: &IpcReq) -> Result<Value, Error> {
    let stream = tokio::net::UnixStream::connect(path).await.map_err(|e| unreachable_msg(path, e))?;
    call_stream(stream, req).await
}

/// Windows: a named pipe. When all pipe instances are busy (the server is creating the next one) the open
/// fails with ERROR_PIPE_BUSY; retry briefly.
#[cfg(windows)]
pub async fn call(path: &Path, req: &IpcReq) -> Result<Value, Error> {
    use tokio::net::windows::named_pipe::ClientOptions;
    const ERROR_PIPE_BUSY: i32 = 231;
    let name = path.to_string_lossy().into_owned();
    let mut tries = 0;
    let client = loop {
        match ClientOptions::new().open(&name) {
            Ok(c) => break c,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && tries < 20 => {
                tries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            Err(e) => return Err(unreachable_msg(path, e)),
        }
    };
    // Only talk to a pipe this user's hushd made: one created first by another account gets nothing (M24).
    {
        use std::os::windows::io::AsRawHandle;
        match crate::winsec::owned_by_current_user(client.as_raw_handle() as _) {
            Ok(true) => {}
            Ok(false) => return Err(Error::msg(format!("{name} belongs to another account; not sending anything to it"))),
            Err(e) => return Err(Error::msg(format!("cannot check who owns {name}: {e}"))),
        }
    }
    call_stream(client, req).await
}

#[cfg(not(any(unix, windows)))]
pub async fn call(_path: &Path, _req: &IpcReq) -> Result<Value, Error> {
    Err(Error::msg("local control is not implemented on this platform"))
}
