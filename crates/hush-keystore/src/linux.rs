//! Linux Secret Service backend (GNOME Keyring, KWallet's ksecretd, KeePassXC, ...).
//!
//! Items live in the default collection, found by the attributes `application=<service>` and
//! `name=<name>`. The D-Bus conversation runs on a dedicated worker thread with its own runtime,
//! so the blocking `KeyStore` methods are safe to call from any context, including inside tokio.
//!
//! `SecretServiceStore::new` fails when no Secret Service is reachable or the collection cannot
//! be unlocked; callers should then fall back to `FileKeyStore`.

use crate::{KeyStore, KeyStoreError, Result};
use oo7::dbus::{Collection, Service};
use std::collections::HashMap;
use std::sync::mpsc;
use zeroize::Zeroizing;

enum Op {
    Get,
    Put(Vec<u8>),
    Delete,
}

struct Job {
    name: String,
    op: Op,
    reply: mpsc::Sender<Result<Option<Zeroizing<Vec<u8>>>>>,
}

pub struct SecretServiceStore {
    tx: mpsc::Sender<Job>,
}

fn be(e: impl std::fmt::Display) -> KeyStoreError {
    KeyStoreError::Backend(format!("secret service: {e}"))
}

impl SecretServiceStore {
    /// Connects to the session's Secret Service and unlocks the default collection (this may
    /// show the user a prompt).
    pub fn new(service: impl Into<String>) -> Result<Self> {
        let app = service.into();
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        std::thread::Builder::new()
            .name("hush-secret-service".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => return drop(ready_tx.send(Err(be(e)))),
                };
                rt.block_on(async move {
                    let col = match connect().await {
                        Ok(c) => {
                            let _ = ready_tx.send(Ok(()));
                            c
                        }
                        Err(e) => return drop(ready_tx.send(Err(e))),
                    };
                    // `recv` blocks this thread, which is fine: it only serves this queue.
                    while let Ok(job) = rx.recv() {
                        let r = handle(&col, &app, &job.name, job.op).await;
                        let _ = job.reply.send(r);
                    }
                });
            })
            .map_err(be)?;
        ready_rx.recv().map_err(|_| be("worker exited"))??;
        Ok(Self { tx })
    }

    fn call(&self, name: &str, op: Op) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let (reply, rx) = mpsc::channel();
        self.tx.send(Job { name: name.to_owned(), op, reply }).map_err(|_| be("worker stopped"))?;
        rx.recv().map_err(|_| be("worker stopped"))?
    }
}

async fn connect() -> Result<Collection> {
    let svc = Service::new().await.map_err(be)?;
    let col = svc.default_collection().await.map_err(be)?;
    if col.is_locked().await.map_err(be)? {
        col.unlock(None).await.map_err(be)?;
        if col.is_locked().await.map_err(be)? {
            return Err(be("default collection is locked"));
        }
    }
    Ok(col)
}

async fn handle(col: &Collection, app: &str, name: &str, op: Op) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let attrs: HashMap<&str, &str> = HashMap::from([("application", app), ("name", name)]);
    match op {
        Op::Get => match col.search_items(&attrs).await.map_err(be)?.first() {
            Some(item) => {
                let s = item.secret().await.map_err(be)?;
                Ok(Some(Zeroizing::new(s.as_bytes().to_vec())))
            }
            None => Ok(None),
        },
        Op::Put(secret) => {
            let secret = Zeroizing::new(secret);
            col.create_item(&format!("Hush: {name}"), &attrs, oo7::Secret::blob(&*secret), true, None)
                .await
                .map_err(be)?;
            Ok(None)
        }
        Op::Delete => {
            for item in col.search_items(&attrs).await.map_err(be)? {
                item.delete(None).await.map_err(be)?;
            }
            Ok(None)
        }
    }
}

impl KeyStore for SecretServiceStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.call(name, Op::Get)
    }
    fn put(&self, name: &str, secret: &[u8]) -> Result<()> {
        self.call(name, Op::Put(secret.to_vec())).map(|_| ())
    }
    fn delete(&self, name: &str) -> Result<()> {
        self.call(name, Op::Delete).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a running, unlockable Secret Service (a desktop session). Run with `--ignored`.
    #[test]
    #[ignore]
    fn secret_service_conforms() {
        let s = SecretServiceStore::new(format!("app.hush.test.{}", std::process::id())).expect("secret service available");
        crate::conformance(&s, "profile/device-key");
        // Binary data with NULs and non-UTF-8 survives the round trip.
        let blob = [0u8, 255, 1, 128, 0];
        s.put("bin", &blob).unwrap();
        assert_eq!(&**s.get("bin").unwrap().unwrap(), &blob);
        s.delete("bin").unwrap();
    }

    /// The store must also work when called from inside a tokio runtime.
    #[test]
    #[ignore]
    fn usable_inside_tokio() {
        let s = SecretServiceStore::new(format!("app.hush.test.{}", std::process::id())).expect("secret service available");
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        rt.block_on(async { crate::conformance(&s, "in-tokio") });
    }
}
