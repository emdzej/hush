//! Length-prefixed CBOR messages on a QUIC stream.

use crate::{Error, Result};
use serde::{de::DeserializeOwned, Serialize};

const MAX_MSG: usize = 16 * 1024 * 1024;

pub async fn write_msg<T: Serialize>(send: &mut quinn::SendStream, msg: &T) -> Result<()> {
    let mut buf = Vec::new();
    ciborium::into_writer(msg, &mut buf).map_err(|_| Error::Malformed)?;
    if buf.len() > MAX_MSG {
        return Err(Error::TooLarge);
    }
    send.write_all(&(buf.len() as u32).to_be_bytes()).await.map_err(|e| Error::Io(e.to_string()))?;
    send.write_all(&buf).await.map_err(|e| Error::Io(e.to_string()))
}

pub async fn read_msg<T: DeserializeOwned>(recv: &mut quinn::RecvStream) -> Result<T> {
    read_msg_max(recv, MAX_MSG).await
}

/// Like [`read_msg`], refusing messages longer than `max` before reading them (for peers not yet trusted).
pub async fn read_msg_max<T: DeserializeOwned>(recv: &mut quinn::RecvStream, max: usize) -> Result<T> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await.map_err(|e| Error::Io(e.to_string()))?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max.min(MAX_MSG) {
        return Err(Error::TooLarge);
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await.map_err(|e| Error::Io(e.to_string()))?;
    ciborium::from_reader(buf.as_slice()).map_err(|_| Error::Malformed)
}
