//! A QUIC endpoint that both dials and accepts, authenticating peers by device key.

use crate::tls::{cert_public_key, device_cert, provider, PinVerifier, Policy};
use crate::{Error, Result};
use hush_core::identity::{DeviceKey, PublicKey};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use rustls::pki_types::CertificateDer;
use std::net::SocketAddr;
use std::sync::Arc;

const ALPN: &[u8] = b"hush/1";

pub struct Node {
    endpoint: quinn::Endpoint,
    key: PublicKey,
}

/// An authenticated connection. `key` is the peer's device key as proven in the handshake.
pub struct Peer {
    pub conn: quinn::Connection,
    pub key: PublicKey,
}

impl Peer {
    fn from_conn(conn: quinn::Connection) -> Result<Self> {
        let certs = conn
            .peer_identity()
            .and_then(|i| i.downcast::<Vec<CertificateDer<'static>>>().ok())
            .ok_or(Error::NoPeerCert)?;
        let key = cert_public_key(certs.first().ok_or(Error::NoPeerCert)?)?;
        Ok(Self { conn, key })
    }
}

impl Node {
    /// Bind a UDP socket. `policy` is applied to every peer, inbound and outbound.
    pub fn bind(addr: SocketAddr, device: &DeviceKey, policy: Policy) -> Result<Self> {
        let (cert, key) = device_cert(device)?;
        let verifier = PinVerifier::new(policy);
        let versions = &[&rustls::version::TLS13];

        let mut server = rustls::ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(versions)
            .map_err(|e| Error::Tls(e.to_string()))?
            .with_client_cert_verifier(verifier.clone())
            .with_single_cert(vec![cert.clone()], key.clone_key())
            .map_err(|e| Error::Tls(e.to_string()))?;
        server.alpn_protocols = vec![ALPN.to_vec()];

        let mut client = rustls::ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(versions)
            .map_err(|e| Error::Tls(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_client_auth_cert(vec![cert], key)
            .map_err(|e| Error::Tls(e.to_string()))?;
        client.alpn_protocols = vec![ALPN.to_vec()];

        let server_cfg = quinn::ServerConfig::with_crypto(Arc::new(
            QuicServerConfig::try_from(server).map_err(|e| Error::Tls(e.to_string()))?,
        ));
        let mut endpoint = quinn::Endpoint::server(server_cfg, addr).map_err(|e| Error::Io(e.to_string()))?;
        endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(
            QuicClientConfig::try_from(client).map_err(|e| Error::Tls(e.to_string()))?,
        )));
        Ok(Self { endpoint, key: device.public() })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.endpoint.local_addr().map_err(|e| Error::Io(e.to_string()))
    }

    pub fn public_key(&self) -> PublicKey {
        self.key
    }

    pub async fn connect(&self, addr: SocketAddr) -> Result<Peer> {
        let conn = self
            .endpoint
            .connect(addr, "hush")
            .map_err(|e| Error::Connect(e.to_string()))?
            .await?;
        Peer::from_conn(conn)
    }

    /// Next inbound connection. `None` once the endpoint is closed. A peer that
    /// fails authentication yields `Some(Err(_))` and is dropped.
    pub async fn accept(&self) -> Option<Result<Peer>> {
        let incoming = self.endpoint.accept().await?;
        Some(match incoming.await {
            Ok(conn) => Peer::from_conn(conn),
            Err(e) => Err(Error::Connection(e)),
        })
    }

    pub fn close(&self) {
        self.endpoint.close(0u32.into(), b"bye");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{read_msg, write_msg};
    use crate::tls::{policy_any, policy_set};
    use std::collections::HashSet;
    use std::sync::RwLock;
    use std::time::Duration;

    fn lo() -> SocketAddr {
        "127.0.0.1:0".parse().unwrap()
    }
    fn trust(keys: &[PublicKey]) -> Policy {
        policy_set(Arc::new(RwLock::new(keys.iter().copied().collect::<HashSet<_>>())))
    }
    async fn t<F: std::future::Future>(f: F) -> F::Output {
        tokio::time::timeout(Duration::from_secs(10), f).await.expect("timed out")
    }

    #[tokio::test]
    async fn mutually_trusted_peers_exchange_messages() {
        let (a, b) = (DeviceKey::generate(), DeviceKey::generate());
        let na = Node::bind(lo(), &a, trust(&[b.public()])).unwrap();
        let nb = Node::bind(lo(), &b, trust(&[a.public()])).unwrap();
        let addr = nb.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let peer = nb.accept().await.unwrap().unwrap();
            assert_eq!(peer.key, a.public());
            let (mut send, mut recv) = peer.conn.accept_bi().await.unwrap();
            let msg: String = read_msg(&mut recv).await.unwrap();
            write_msg(&mut send, &format!("echo:{msg}")).await.unwrap();
            send.finish().unwrap();
            peer.conn.closed().await; // keep alive until the client has read the reply
            nb
        });

        let peer = t(na.connect(addr)).await.unwrap();
        assert_eq!(peer.key, b.public());
        let (mut send, mut recv) = peer.conn.open_bi().await.unwrap();
        write_msg(&mut send, &"ping".to_string()).await.unwrap();
        let reply: String = t(read_msg(&mut recv)).await.unwrap();
        assert_eq!(reply, "echo:ping");
        peer.conn.close(0u32.into(), b"done");
        let _ = t(server).await;
    }

    #[tokio::test]
    async fn dialer_rejects_untrusted_server() {
        let (a, b, stranger) = (DeviceKey::generate(), DeviceKey::generate(), DeviceKey::generate());
        let na = Node::bind(lo(), &a, trust(&[b.public()])).unwrap();
        // The server is `stranger`, which A does not trust.
        let ns = Node::bind(lo(), &stranger, policy_any()).unwrap();
        let addr = ns.local_addr().unwrap();
        tokio::spawn(async move { let _ = ns.accept().await; });
        assert!(t(na.connect(addr)).await.is_err());
    }

    #[tokio::test]
    async fn server_rejects_untrusted_client() {
        let (a, stranger) = (DeviceKey::generate(), DeviceKey::generate());
        let na = Node::bind(lo(), &a, trust(&[])).unwrap(); // trusts nobody
        let ns = Node::bind(lo(), &stranger, policy_any()).unwrap();
        let addr = na.local_addr().unwrap();

        let dial = tokio::spawn(async move {
            // TLS 1.3 lets the client finish first; the failure shows up when it uses the connection.
            match ns.connect(addr).await {
                Err(_) => true,
                Ok(p) => match p.conn.open_bi().await {
                    Err(_) => true,
                    Ok((mut s, mut r)) => write_msg(&mut s, &1u8).await.is_err() || read_msg::<u8>(&mut r).await.is_err(),
                },
            }
        });
        let accepted = t(na.accept()).await.unwrap();
        assert!(accepted.is_err(), "untrusted client must not be accepted");
        assert!(t(dial).await.unwrap(), "untrusted client must not be able to talk");
    }

    #[tokio::test]
    async fn trust_set_changes_take_effect() {
        let (a, b) = (DeviceKey::generate(), DeviceKey::generate());
        let set = Arc::new(RwLock::new(HashSet::new()));
        let na = Node::bind(lo(), &a, policy_set(set.clone())).unwrap();
        let nb = Node::bind(lo(), &b, policy_any()).unwrap();
        let addr = na.local_addr().unwrap();

        // The server reports each accept verdict, so the test can order its steps
        // (TLS 1.3 lets the client finish before the server has verified it).
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(r) = na.accept().await {
                let ok = r.is_ok();
                let _keep = r; // hold the connection open while the test uses it
                let _ = tx.send(ok);
                if ok {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    return;
                }
            }
        });

        let _untrusted = nb.connect(addr).await;
        assert!(!t(rx.recv()).await.unwrap(), "unknown device must be refused");

        set.write().unwrap().insert(b.public());
        let p = t(nb.connect(addr)).await.unwrap();
        assert!(t(rx.recv()).await.unwrap(), "after trusting, the device is accepted");
        assert!(p.conn.open_bi().await.is_ok());
    }
}
