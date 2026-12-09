//! Whole-system tests: several daemons in one process talking over real QUIC on loopback.

use hush_daemon::{Config, Daemon};
use hush_keystore::MemoryKeyStore;
use hush_vault::Entry;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

async fn start(dir: &std::path::Path, name: &str, ks: Arc<MemoryKeyStore>) -> Daemon {
    let mut cfg = Config::new(dir, ks);
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.device_name = name.into();
    cfg.mdns = false;
    cfg.clipboard = false;
    cfg.maintain_every = Duration::from_millis(150);
    Daemon::start(cfg).await.unwrap()
}

async fn new_device(name: &str) -> (Daemon, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), name, Arc::new(MemoryKeyStore::new())).await;
    (d, dir)
}

/// Poll until `f` yields Some, or fail after 10 s.
async fn eventually<T, F: Future<Output = Option<T>>>(what: &str, mut f: impl FnMut() -> F) -> T {
    for _ in 0..100 {
        if let Some(v) = f().await {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out waiting for: {what}");
}

fn entry(title: &str, pw: &str) -> Entry {
    Entry { title: title.into(), url: format!("https://{title}.test"), username: "me".into(), password: pw.into(), notes: String::new(), otp: String::new(), wifi: None, fields: Vec::new() }
}

/// Create an identity on `a` and bring `b` into it, checking the codes match.
async fn pair(a: &Daemon, b: &Daemon) {
    if !a.initialized() {
        a.init().unwrap();
    }
    let code_b = b.join_start(vec![a.local_addr().unwrap()]).await.unwrap();
    let pending = eventually("pending join on A", || async { a.pending().first().cloned() }).await;
    assert_eq!(pending.0, code_b, "both screens must show the same code");
    a.resolve_join(&code_b, true).unwrap();
    b.join_confirm(true).unwrap(); // the person checks the code on B too
    eventually("B joined", || async { b.initialized().then_some(()) }).await;
    // From here on they find each other: B knows A's address, A learns B's from the dial.
    a.note_peer(b.device_key(), "B".into(), vec![b.local_addr().unwrap()]);
    b.note_peer(a.device_key(), "A".into(), vec![a.local_addr().unwrap()]);
}

#[tokio::test]
async fn second_device_joins_and_vault_syncs() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;

    let phrase = a.init_named("Michał").unwrap();
    assert_eq!(phrase.split_whitespace().count(), 24);
    let id = a.vault_put(None, &entry("github", "hunter2")).unwrap();

    pair(&a, &b).await;
    assert_eq!(b.devices().unwrap().len(), 2);
    // The joining device learns the identity's name from the grant...
    assert_eq!(b.status().identity_name.as_deref(), Some("Michał"));
    // ...and a rename on either side reaches the other.
    b.set_identity_name("Family").unwrap();
    eventually("rename reaches A", || async { (a.status().identity_name.as_deref() == Some("Family")).then_some(()) }).await;

    // The entry made before joining reaches B, decrypted with the shared vault key.
    let got = eventually("vault entry on B", || async { b.vault_get(&id).unwrap() }).await;
    assert_eq!(got.password, "hunter2");

    // A change on B reaches A, and a delete propagates as a tombstone.
    let id2 = b.vault_put(None, &entry("bank", "s3cret")).unwrap();
    eventually("B's entry on A", || async { a.vault_get(&id2).unwrap() }).await;
    a.vault_delete(&id).unwrap();
    eventually("delete on B", || async { b.vault_get(&id).unwrap().is_none().then_some(()) }).await;
    assert_eq!(b.vault_list().unwrap().len(), 1);
}

#[tokio::test]
async fn clips_are_announced_eagerly_and_fetched_lazily() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    pair(&a, &b).await;
    eventually("link up", || async { (a.status().connected > 0 && b.status().connected > 0).then_some(()) }).await;
    assert!(!a.status().previews, "previews are off by default");

    // Previews off: the other device learns the kind and size, not the text, until it fetches the content.
    let id = a.clip_capture(b"https://example.com/pricing", "text/plain", false).unwrap();
    let hex_id = hex::encode(id);
    let row = eventually("announcement on B", || async {
        b.clip_list(10).unwrap().into_iter().find(|c| c.id == hex_id)
    })
    .await;
    assert!(!row.cached, "content must not travel until it is needed");
    assert!(row.online);
    assert_eq!(row.snippet, None, "no preview leaves the device while previews are off");
    assert_eq!(row.size, 27);
    // The copying device still shows its own preview.
    assert_eq!(a.clip_list(10).unwrap().iter().find(|c| c.id == hex_id).unwrap().snippet.as_deref(), Some("https://example.com/pricing"));

    let bytes = b.clip_content(&id).await.unwrap();
    assert_eq!(bytes, b"https://example.com/pricing");
    let row = b.clip_list(10).unwrap().into_iter().find(|c| c.id == hex_id).unwrap();
    assert!(row.cached);
    assert_eq!(row.snippet.as_deref(), Some("https://example.com/pricing"), "a preview once the content is here");

    // Previews on: announced with the first characters, and the setting survives in the store.
    a.set_previews(true).unwrap();
    assert!(a.status().previews);
    let id2 = a.clip_capture(b"meeting at 3", "text/plain", false).unwrap();
    let row = eventually("previewed clip", || async {
        b.clip_list(10).unwrap().into_iter().find(|c| c.id == hex::encode(id2))
    })
    .await;
    assert!(!row.cached);
    assert_eq!(row.snippet.as_deref(), Some("meeting at 3"));

    // Concealed clips announce no preview, and show none even where the content is.
    let secret = a.clip_capture(b"hunter2", "text/plain", true).unwrap();
    let row = eventually("concealed clip", || async {
        b.clip_list(10).unwrap().into_iter().find(|c| c.id == hex::encode(secret))
    })
    .await;
    assert_eq!(row.snippet, None);
    assert_eq!(a.clip_list(10).unwrap().iter().find(|c| c.id == hex::encode(secret)).unwrap().snippet, None);
}

#[tokio::test]
async fn a_stranger_cannot_join_without_approval_or_read_anything() {
    let (a, _da) = new_device("laptop").await;
    let (c, _dc) = new_device("stranger").await;
    a.init().unwrap();
    a.vault_put(None, &entry("secret", "pw")).unwrap();
    a.clip_capture(b"private", "text/plain", false).unwrap();

    // The stranger asks to join. Nothing happens until a human approves.
    let code = c.join_start(vec![a.local_addr().unwrap()]).await.unwrap();
    eventually("pending", || async { (!a.pending().is_empty()).then_some(()) }).await;
    assert!(!c.initialized());
    assert_eq!(a.devices().unwrap().len(), 1);

    // Denying ends it, and the stranger learns nothing.
    a.resolve_join(&code, false).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!c.initialized());
    assert!(c.vault_list().is_err(), "an uninitialised device has no vault");
    assert!(c.clip_list(10).unwrap().is_empty());
    assert_eq!(a.devices().unwrap().len(), 1, "a denied device gets no certificate");
}

#[tokio::test]
async fn state_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ks = Arc::new(MemoryKeyStore::new());
    let id;
    {
        let a = start(dir.path(), "laptop", ks.clone()).await;
        a.init().unwrap();
        id = a.vault_put(None, &entry("persisted", "pw")).unwrap();
        a.add_peer("100.64.0.7:4433".parse().unwrap());
    }
    // Same data dir and key store, new process-equivalent.
    let a = start(dir.path(), "laptop", ks).await;
    assert!(a.initialized());
    assert_eq!(a.vault_get(&id).unwrap().unwrap().password, "pw");
    assert_eq!(a.devices().unwrap().len(), 1);
    assert_eq!(a.manual_peers(), vec!["100.64.0.7:4433".parse().unwrap()], "manual peers must survive a restart");
    drop(a);

}

#[tokio::test]
async fn a_renamed_device_recertifies_itself() {
    let dir = tempfile::tempdir().unwrap();
    let ks = Arc::new(MemoryKeyStore::new());
    {
        let a = start(dir.path(), "device", ks.clone()).await;
        a.init().unwrap();
        a.shutdown();
    }
    let a = start(dir.path(), "Michał's MacBook", ks).await;
    let certs = a.devices().unwrap();
    assert_eq!(certs.len(), 1);
    assert_eq!(certs[0].name, "Michał's MacBook");
}

#[tokio::test]
async fn the_join_code_depends_on_both_keys_and_both_nonces() {
    use hush_core::identity::DeviceKey;
    use hush_daemon::sas;
    let (x, y, z) = (DeviceKey::generate().public(), DeviceKey::generate().public(), DeviceKey::generate().public());
    let (n1, n2, n3) = ([1u8; 32], [2u8; 32], [3u8; 32]);
    let code = sas(&x, &y, &n1, &n2);
    assert_eq!(code.len(), 7);
    assert_eq!(code, sas(&x, &y, &n1, &n2));
    assert_ne!(code, sas(&x, &z, &n1, &n2), "a different peer gives a different code");
    assert_ne!(code, sas(&z, &y, &n1, &n2));
    assert_ne!(code, sas(&x, &y, &n3, &n2), "so does a different nonce on either side");
    assert_ne!(code, sas(&x, &y, &n1, &n3));
}

/// A raw client that speaks the join exchange by hand, as an attacker would.
async fn raw_request(conn: &quinn::Connection, req: &hush_daemon::proto::Req) -> hush_daemon::proto::Resp {
    use hush_net::frame::{read_msg, write_msg};
    let (mut s, mut r) = conn.open_bi().await.unwrap();
    write_msg(&mut s, req).await.unwrap();
    s.finish().unwrap();
    tokio::time::timeout(Duration::from_secs(5), read_msg(&mut r)).await.unwrap().unwrap()
}

#[tokio::test]
async fn a_joiner_cannot_choose_its_code() {
    use hush_core::identity::DeviceKey;
    use hush_daemon::proto::{Req, Resp};
    use hush_daemon::{join_commit, sas};

    let (a, _da) = new_device("laptop").await;
    a.init().unwrap();
    let key = DeviceKey::generate();
    let rogue = hush_net::Node::bind("127.0.0.1:0".parse().unwrap(), &key, hush_net::policy_any()).unwrap();
    let peer = rogue.connect(a.local_addr().unwrap()).await.unwrap();
    let (me, them) = (key.public(), a.device_key());

    // The first exchange, whose code came from the keys alone, is refused outright.
    assert!(matches!(raw_request(&peer.conn, &Req::Join { name: "old".into() }).await, Resp::Err(_)));
    // Revealing without having committed gets nowhere.
    assert!(matches!(raw_request(&peer.conn, &Req::JoinReveal { nonce: [7; 32] }).await, Resp::Err(_)));

    // Commit to one nonce, then (having seen the approver's) reveal another that would give a nicer code.
    let Resp::JoinNonce(_) = raw_request(&peer.conn, &Req::JoinBegin { name: "phone".into(), commit: join_commit(&me, &them, &[1; 32]), enc: None }).await else {
        panic!("expected the approver's nonce");
    };
    assert!(matches!(raw_request(&peer.conn, &Req::JoinReveal { nonce: [2; 32] }).await, Resp::Err(_)));
    // The offer is spent: even the committed nonce is no longer accepted, so every guess costs a new exchange.
    assert!(matches!(raw_request(&peer.conn, &Req::JoinReveal { nonce: [1; 32] }).await, Resp::Err(_)));
    assert!(a.pending().is_empty(), "nothing reached the approval prompt");

    // An honest exchange shows the code both sides compute, with the name cleaned up for the prompt.
    let long = format!("ph\u{7}one{}", "x".repeat(500));
    let Resp::JoinNonce(theirs) = raw_request(&peer.conn, &Req::JoinBegin { name: long, commit: join_commit(&me, &them, &[3; 32]), enc: None }).await else {
        panic!("expected the approver's nonce");
    };
    let conn = peer.conn.clone();
    tokio::spawn(async move { raw_request(&conn, &Req::JoinReveal { nonce: [3; 32] }).await });
    let (code, name, _) = eventually("pending join", || async { a.pending().first().cloned() }).await;
    assert_eq!(code, sas(&me, &them, &[3; 32], &theirs));
    assert_eq!(name.chars().count(), 64);
    assert!(!name.contains('\u{7}'));
}

#[tokio::test]
async fn unauthenticated_peers_are_refused_every_data_request() {
    use hush_core::identity::DeviceKey;
    use hush_daemon::proto::{Req, Resp};
    use hush_net::frame::{read_msg, write_msg};

    let (a, _da) = new_device("laptop").await;
    a.init().unwrap();
    a.vault_put(None, &entry("secret", "pw")).unwrap();
    let clip = a.clip_capture(b"private", "text/plain", false).unwrap();

    // A raw QUIC client with a key A has never certified.
    let rogue = hush_net::Node::bind("127.0.0.1:0".parse().unwrap(), &DeviceKey::generate(), hush_net::policy_any()).unwrap();
    let peer = rogue.connect(a.local_addr().unwrap()).await.unwrap();

    for req in [Req::PullOps, Req::OpsDigest, Req::PullOpsPage { offset: 0 }, Req::PullCerts, Req::ListClips, Req::FetchRange { id: clip, offset: 0, len: 10 }, Req::PushOps(vec![]), Req::PushClips(vec![])] {
        let name = format!("{req:?}");
        let (mut s, mut r) = peer.conn.open_bi().await.unwrap();
        write_msg(&mut s, &req).await.unwrap();
        s.finish().unwrap();
        let resp: Resp = tokio::time::timeout(Duration::from_secs(5), read_msg(&mut r)).await.unwrap().unwrap();
        assert!(matches!(resp, Resp::Err(_)), "{name} must be refused, got {resp:?}");
    }
}

/// Needs working multicast on this machine, so it is opt-in: `cargo test -- --ignored mdns`.
#[tokio::test]
#[ignore]
async fn mdns_finds_peers_without_manual_addresses() {
    async fn with_mdns(name: &str) -> (Daemon, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config::new(dir.path(), Arc::new(MemoryKeyStore::new()));
        cfg.listen = "0.0.0.0:0".parse().unwrap();
        cfg.device_name = name.into();
        cfg.clipboard = false;
        cfg.maintain_every = Duration::from_millis(300);
        (Daemon::start(cfg).await.unwrap(), dir)
    }
    let (a, _da) = with_mdns("laptop-mdns").await;
    let (b, _db) = with_mdns("phone-mdns").await;
    a.init().unwrap();

    // B can see A's network before joining.
    let found = eventually("A discovered by B", || async {
        b.discovered().into_iter().find(|d| d.key == hex::encode(a.device_key()))
    })
    .await;
    assert_eq!(found.name, "laptop-mdns");
    assert!(!found.addrs.is_empty());
    assert_eq!(Some(found.net.clone()), a.status().net_id);

    // Join via the discovered address, then they must connect to each other via discovery alone.
    let code = b.join_start(found.addrs.clone()).await.unwrap();
    eventually("pending", || async { (!a.pending().is_empty()).then_some(()) }).await;
    a.resolve_join(&code, true).unwrap();
    b.join_confirm(true).unwrap();
    eventually("joined", || async { b.initialized().then_some(()) }).await;
    let id = a.vault_put(None, &entry("via-mdns", "pw")).unwrap();
    eventually("entry synced over a discovered link", || async { b.vault_get(&id).unwrap() }).await;
}

#[tokio::test]
async fn large_files_move_in_chunks_with_name_and_hash_checked() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    pair(&a, &b).await;
    eventually("link up", || async { (a.status().connected > 0 && b.status().connected > 0).then_some(()) }).await;

    // 9 MB: three 4 MiB chunks, not compressible, so a short or reordered chunk would be caught.
    let mut data = vec![0u8; 9 * 1024 * 1024 + 123];
    let mut x: u64 = 0x9E3779B97F4A7C15;
    for b in data.iter_mut() {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        *b = x as u8;
    }
    let id = a.clip_capture_named(&data, "application/pdf", Some("report.pdf".into()), false).unwrap();

    let row = eventually("announcement", || async { b.clip_list(10).unwrap().into_iter().find(|c| c.id == hex::encode(id)) }).await;
    assert_eq!(row.name.as_deref(), Some("report.pdf"));
    assert_eq!(row.size, data.len() as u64);
    assert!(!row.cached);
    assert_eq!(row.snippet, None, "no preview for binary content");

    let got = b.clip_content(&id).await.unwrap();
    assert_eq!(got.len(), data.len());
    assert!(got == data, "content must arrive intact");
    assert!(b.clip_list(10).unwrap()[0].cached);
}

#[tokio::test]
async fn oversized_clips_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = Config::new(dir.path(), Arc::new(MemoryKeyStore::new()));
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.mdns = false;
    cfg.clipboard = false;
    cfg.max_clip_bytes = 1024;
    let a = Daemon::start(cfg).await.unwrap();
    a.init().unwrap();
    assert!(a.clip_capture(&vec![1u8; 1024], "application/octet-stream", false).is_ok());
    let err = a.clip_capture(&vec![1u8; 1025], "application/octet-stream", false).unwrap_err();
    assert!(err.to_string().contains("too large"), "{err}");
}

/// Bring `b` into `a`'s network and let it find `others` (already members) directly.
async fn add_member(a: &Daemon, b: &Daemon, others: &[&Daemon]) {
    pair(a, b).await;
    for o in others {
        o.note_peer(b.device_key(), "x".into(), vec![b.local_addr().unwrap()]);
        b.note_peer(o.device_key(), "x".into(), vec![o.local_addr().unwrap()]);
    }
}

async fn all_connected(ds: &[&Daemon]) {
    let want = ds.len() - 1;
    eventually("mesh up", || async { ds.iter().all(|d| d.status().connected >= want).then_some(()) }).await;
}

#[tokio::test]
async fn removed_device_loses_access_to_new_data_and_peers_follow() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    let (c, _dc) = new_device("tablet").await;
    add_member(&a, &b, &[]).await;
    add_member(&a, &c, &[&b]).await;
    all_connected(&[&a, &b, &c]).await;

    let before = a.vault_put(None, &entry("before", "old-pw")).unwrap();
    eventually("C has it", || async { c.vault_get(&before).unwrap() }).await;
    // What C can compute with what it holds: the Bluetooth token its devices show right now.
    let token_c_knows = c.presence_token().unwrap();
    assert_eq!(a.presence_token(), Some(token_c_knows));

    a.remove_device(&c.device_key()).await.unwrap();
    assert_eq!(a.devices().unwrap().len(), 2);

    // B learns of the removal from A and drops C too.
    eventually("B drops C", || async { (b.devices().unwrap().len() == 2).then_some(()) }).await;
    assert!(c.status().revoked || { eventually("C learns", || async { c.status().revoked.then_some(()) }).await; true });

    // New data uses a new key epoch, sealed to A and B only, readable by both.
    let epoch = a.status().key_epoch.unwrap();
    assert!(epoch > 0);
    eventually("B has the new key", || async { (b.status().key_epoch == Some(epoch)).then_some(()) }).await;
    // The token follows the vault key: A and B still recognise each other, C cannot recognise them (M13).
    let token_now = a.presence_token().unwrap();
    assert_ne!(token_now, token_c_knows);
    assert!(b.presence_matches(&token_now));
    let after = b.vault_put(None, &entry("after", "new-pw")).unwrap();
    eventually("A reads B's new entry", || async { a.vault_get(&after).unwrap() }).await;
    // C, still running, learned of its removal and erased its passwords: keys, entries and all.
    eventually("C erased itself", || async { c.status().key_epoch.is_none().then_some(()) }).await;
    assert!(c.vault_get(&before).is_err(), "nothing left to read");
    assert!(c.vault_list().is_err());
    // The entry C's removal kept stays for everyone else.
    assert_eq!(b.vault_get(&before).unwrap().unwrap().password, "old-pw");

    // It cannot get back in by dialling.
    c.add_peer(a.local_addr().unwrap());
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(a.status().connected, 1, "only B");
}

#[tokio::test]
async fn older_entries_stay_readable_after_a_rotation_and_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let ks = Arc::new(MemoryKeyStore::new());
    let (old, new);
    {
        let a = start(dir.path(), "laptop", ks.clone()).await;
        a.init().unwrap();
        old = a.vault_put(None, &entry("old", "pw-0")).unwrap();
        a.rotate_vault_key().unwrap();
        a.rotate_vault_key().unwrap();
        new = a.vault_put(None, &entry("new", "pw-2")).unwrap();
        a.shutdown();
    }
    let a = start(dir.path(), "laptop", ks).await;
    assert!(a.status().key_epoch.unwrap() > 1);
    assert_eq!(a.vault_get(&old).unwrap().unwrap().password, "pw-0", "the key of an older epoch must be kept");
    assert_eq!(a.vault_get(&new).unwrap().unwrap().password, "pw-2");
    assert_eq!(a.vault_list().unwrap().len(), 2);
}

#[tokio::test]
async fn a_device_that_followed_a_rotation_keeps_the_older_key_across_a_restart() {
    let (a, _da) = new_device("laptop").await;
    let dir_b = tempfile::tempdir().unwrap();
    let ks_b = Arc::new(MemoryKeyStore::new());
    let b = start(dir_b.path(), "phone", ks_b.clone()).await;
    add_member(&a, &b, &[]).await;
    let old = a.vault_put(None, &entry("old", "pw-0")).unwrap();
    a.rotate_vault_key().unwrap();
    let new = a.vault_put(None, &entry("new", "pw-1")).unwrap();
    eventually("B follows the rotation", || async { b.vault_get(&new).ok().flatten() }).await;
    b.shutdown();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let b = start(dir_b.path(), "phone", ks_b).await;
    assert_eq!(b.vault_get(&old).unwrap().unwrap().password, "pw-0");
    assert_eq!(b.vault_get(&new).unwrap().unwrap().password, "pw-1");
}

#[tokio::test]
async fn entries_written_by_a_removed_device_survive_a_restart_and_reach_new_devices() {
    let dir_a = tempfile::tempdir().unwrap();
    let ks_a = Arc::new(MemoryKeyStore::new());
    let a = start(dir_a.path(), "laptop", ks_a.clone()).await;
    a.init().unwrap();
    let (b, _db) = new_device("phone").await;
    pair(&a, &b).await;
    let id = b.vault_put(None, &entry("from-phone", "pw-b")).unwrap();
    eventually("A has it", || async { a.vault_get(&id).unwrap() }).await;

    a.remove_device(&b.device_key()).await.unwrap();
    assert_eq!(a.vault_get(&id).unwrap().unwrap().password, "pw-b");

    a.shutdown();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let a = start(dir_a.path(), "laptop", ks_a).await;
    assert_eq!(a.vault_get(&id).unwrap().unwrap().password, "pw-b", "removal must not hide the phone's entries");
    assert_eq!(a.vault_list().unwrap().len(), 1);

    // A device that joins after the removal gets them too.
    let (c, _dc) = new_device("tablet").await;
    pair(&a, &c).await;
    eventually("C has the phone's entry", || async { c.vault_get(&id).ok().flatten() }).await;
    assert_eq!(c.vault_list().unwrap().len(), 1);
}

#[tokio::test]
async fn offline_device_catches_up_across_a_rotation() {
    let (a, _da) = new_device("laptop").await;
    let dir_b = tempfile::tempdir().unwrap();
    let ks_b = Arc::new(MemoryKeyStore::new());
    let b = start(dir_b.path(), "phone", ks_b.clone()).await;
    let (c, _dc) = new_device("tablet").await;
    add_member(&a, &b, &[]).await;
    add_member(&a, &c, &[&b]).await;
    all_connected(&[&a, &b, &c]).await;

    b.shutdown(); // B goes offline.
    tokio::time::sleep(Duration::from_millis(300)).await;

    a.remove_device(&c.device_key()).await.unwrap();
    let e = a.vault_put(None, &entry("while-away", "pw-2")).unwrap();
    a.rotate_vault_key().unwrap(); // a second rotation, so B must follow a chain of two
    let e2 = a.vault_put(None, &entry("while-away-2", "pw-3")).unwrap();
    let epoch = a.status().key_epoch.unwrap();

    // B comes back (same data and keys) and dials A, which it still remembers.
    let b = start(dir_b.path(), "phone", ks_b).await;
    assert_eq!(b.status().key_epoch, Some(0), "B has not heard about the rotations yet");
    assert_eq!(b.devices().unwrap().len(), 3);
    eventually("B syncs", || async { b.vault_get(&e2).ok().flatten() }).await;
    assert_eq!(b.vault_get(&e).unwrap().unwrap().password, "pw-2");
    assert_eq!(b.status().key_epoch, Some(epoch), "B got both new keys, sealed to it while it was away");
    assert_eq!(b.devices().unwrap().len(), 2, "and learned that C was removed");
}

#[tokio::test]
async fn a_device_cannot_remove_itself_or_strangers() {
    let (a, _da) = new_device("laptop").await;
    a.init().unwrap();
    assert!(a.remove_device(&a.device_key()).await.is_err());
    assert!(a.remove_device(&[7u8; 32]).await.is_err());
}

#[tokio::test]
async fn recovery_phrase_and_backup_restore_everything_after_total_loss() {
    // The original device, with data and a backup the user made.
    let (a, _da) = new_device("laptop").await;
    let phrase = a.init().unwrap();
    a.vault_put(None, &entry("github", "hunter2")).unwrap();
    a.vault_put(None, &entry("bank", "s3cret")).unwrap();
    let backup = hush_vault::export_encrypted(&a.vault_all().unwrap(), "backup-pass").unwrap();
    let net = a.status().net_id.clone();
    drop(a); // every device lost

    // A brand-new device with nothing but the phrase and the backup file.
    let (n, _dn) = new_device("new-laptop").await;
    assert!(n.restore("not a valid phrase at all").is_err());
    assert!(!n.initialized(), "a bad phrase must change nothing");
    n.restore(&phrase).unwrap();
    assert_eq!(n.status().net_id, net, "same identity, so same network id");
    assert!(n.vault_list().unwrap().is_empty(), "the phrase alone restores identity, not data");

    for e in hush_vault::import_encrypted(&backup, "backup-pass").unwrap() {
        n.vault_put(None, &e).unwrap();
    }
    let titles: Vec<_> = n.vault_list().unwrap().into_iter().map(|e| e.title).collect();
    assert_eq!(titles, vec!["bank", "github"]);
    assert!(hush_vault::import_encrypted(&backup, "wrong").is_err());
}

/// Two devices that share no network: after joining (over IP, as joining needs), both restart knowing no
/// addresses, and a link (a stand-in for Bluetooth LE: 185-byte frames, some lost) is all that connects them.
#[tokio::test]
async fn devices_sync_over_a_link_without_any_network() {
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (ka, kb) = (Arc::new(MemoryKeyStore::new()), Arc::new(MemoryKeyStore::new()));
    let a = start(da.path(), "laptop", ka.clone()).await;
    let b = start(db.path(), "phone", kb.clone()).await;
    pair(&a, &b).await;
    a.shutdown();
    b.shutdown();
    drop((a, b));
    tokio::time::sleep(Duration::from_millis(200)).await;

    let a = start(da.path(), "laptop", ka).await;
    let b = start(db.path(), "phone", kb).await;
    let ta = a.presence_token().expect("an identity has a presence token");
    assert!(b.presence_matches(&ta), "B recognises A's token: same identity");
    assert!(!b.presence_matches(&[0u8; 8]));

    // The fake radio: A calls the link 1, B calls it 2; every 17th frame is lost.
    let (mut ra, mut rb) = (a.take_link_frames().unwrap(), b.take_link_frames().unwrap());
    assert!(a.take_link_frames().is_none(), "only one driver gets the frames");
    let (a2, b2) = (a.clone(), b.clone());
    tokio::spawn(async move {
        let mut n = 0u32;
        while let Some(o) = ra.recv().await {
            n += 1;
            assert_eq!(o.link, 1);
            if n % 17 != 0 { b2.link_frame(2, &o.frame); }
        }
    });
    tokio::spawn(async move {
        let mut n = 0u32;
        while let Some(o) = rb.recv().await {
            n += 1;
            if n % 17 != 0 { a2.link_frame(1, &o.frame); }
        }
    });
    b.link_up(2, 185, false);
    a.link_up(1, 185, true); // A is the central: it dials

    let id = a.vault_put(None, &entry("hotel-wifi", "p4ssw0rd!")).unwrap();
    let got = eventually("A's entry reaches B over the link", || async { b.vault_get(&id).unwrap() }).await;
    assert_eq!(got.password, "p4ssw0rd!");
    let id2 = b.vault_put(None, &entry("from-phone", "s3cret")).unwrap();
    eventually("B's entry reaches A over the link", || async { a.vault_get(&id2).unwrap() }).await;
    assert_eq!(a.status().connected, 1);

    a.link_down(1);
    b.link_down(2);
    eventually("the link's connection goes away with it", || async { (a.status().connected == 0).then_some(()) }).await;
}

/// A device rebuilt from the recovery phrase while the identity's other devices still exist: it presents the
/// certificate the phrase signed, they accept it, seal it their vault keys, and it reads everything they have.
#[tokio::test]
async fn a_device_restored_from_the_phrase_rejoins_and_gets_the_vault() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    let phrase = a.init().unwrap();
    pair(&a, &b).await;
    let old = a.vault_put(None, &entry("github", "hunter2")).unwrap();
    eventually("B has it", || async { b.vault_get(&old).unwrap() }).await;

    let (n, _dn) = new_device("new-laptop").await;
    n.restore(&phrase).unwrap();
    assert!(n.vault_get(&old).unwrap().is_none(), "nothing yet: it has only its own new key");
    n.note_peer(a.device_key(), "A".into(), vec![a.local_addr().unwrap()]);

    let got = eventually("N reads A's entry", || async { n.vault_get(&old).unwrap() }).await;
    assert_eq!(got.password, "hunter2");
    eventually("A counts N", || async { (a.devices().unwrap().len() == 3).then_some(()) }).await;
    eventually("B learns of N from A", || async { (b.devices().unwrap().len() == 3).then_some(()) }).await;

    // And the other way: what N writes, under its own key, A and B can read.
    let new = n.vault_put(None, &entry("bank", "s3cret")).unwrap();
    eventually("A reads N's entry", || async { a.vault_get(&new).ok().flatten() }).await;
    eventually("B reads N's entry", || async { b.vault_get(&new).ok().flatten() }).await;
}

/// No device keeps the identity key. A joined device gets the identity's charter (the key backups are sealed to)
/// with the grant, never the key itself.
#[tokio::test]
async fn joined_devices_hold_the_charter_but_not_the_identity_key() {
    let (a, _da) = new_device("laptop").await;
    let kb = Arc::new(MemoryKeyStore::new());
    let db = tempfile::tempdir().unwrap();
    let b = start(db.path(), "phone", kb.clone()).await;
    let phrase = a.init().unwrap();
    pair(&a, &b).await;
    let id = hush_core::identity::Identity::from_recovery_phrase(&phrase).unwrap();
    let (ca, cb) = (a.charter().expect("A has a charter"), b.charter().expect("B got it in the grant"));
    assert_eq!(ca.backup, id.backup_key().public());
    assert_eq!(cb.backup, ca.backup);
    use hush_keystore::KeyStore;
    assert!(kb.get("default/identity-seed").unwrap().is_none());
}

/// An install from before devices vouched for each other kept the identity key in the keystore. Starting up
/// deletes it.
#[tokio::test]
async fn a_stored_identity_key_is_deleted_on_start() {
    use hush_keystore::KeyStore;
    let dir = tempfile::tempdir().unwrap();
    let ks = Arc::new(MemoryKeyStore::new());
    let a = start(dir.path(), "laptop", ks.clone()).await;
    let phrase = a.init().unwrap();
    let charter = a.charter().unwrap();
    a.shutdown();
    drop(a);
    tokio::time::sleep(Duration::from_millis(200)).await;

    let seed = hush_core::identity::Identity::from_recovery_phrase(&phrase).unwrap().seed();
    ks.put("default/identity-seed", &*seed).unwrap();
    let a = start(dir.path(), "laptop", ks.clone()).await;
    assert!(ks.get("default/identity-seed").unwrap().is_none(), "the identity key must not stay on the device");
    assert_eq!(a.charter().unwrap().backup, charter.backup);
    assert!(a.status().initialized);
}

/// Every device lost: a new one, the recovery phrase and an automatic backup file bring the passwords back.
/// The file cannot be opened without the phrase.
#[tokio::test]
async fn automatic_backups_bring_everything_back_with_the_phrase() {
    let backups = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = Config::new(dir.path(), Arc::new(MemoryKeyStore::new()));
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.mdns = false;
    cfg.clipboard = false;
    cfg.maintain_every = Duration::from_millis(50);
    cfg.backup_dir = Some(backups.path().into());
    cfg.backup_every = Duration::from_millis(300);
    cfg.backup_keep = 2;
    let a = Daemon::start(cfg).await.unwrap();
    let phrase = a.init().unwrap();
    let gh = a.vault_put(None, &entry("github", "hunter2")).unwrap();
    a.vault_put(None, &entry("bank", "s3cret")).unwrap();

    eventually("a backup is written", || async { (!hush_daemon::backup::list(backups.path()).is_empty()).then_some(()) }).await;
    assert!(a.status().last_backup_ms.is_some());
    let file = std::fs::read(hush_daemon::backup::list(backups.path()).pop().unwrap()).unwrap();
    assert!(!file.windows(7).any(|w| w == b"hunter2"));
    drop(a);

    let (n, _dn) = new_device("new-laptop").await;
    let (_, other) = hush_core::identity::Identity::generate();
    assert!(n.restore_backup(&other, &file).is_err(), "another phrase cannot open it");
    assert!(!n.initialized(), "and changes nothing");
    assert_eq!(n.restore_backup(&phrase, &file).unwrap(), 2);
    assert_eq!(n.vault_get(&gh).unwrap().unwrap().password, "hunter2", "entries keep their ids");
    assert_eq!(n.restore_backup(&phrase, &file).unwrap(), 0, "restoring twice adds nothing");
    let titles: Vec<_> = n.vault_list().unwrap().into_iter().map(|e| e.title).collect();
    assert_eq!(titles, vec!["bank", "github"]);
}

/// The recovery phrase can remove a device too; a wrong phrase cannot.
#[tokio::test]
async fn the_recovery_phrase_removes_a_device() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    let phrase = a.init().unwrap();
    pair(&a, &b).await;
    all_connected(&[&a, &b]).await;
    let (_, wrong) = hush_core::identity::Identity::generate();
    assert!(a.remove_device_with_phrase(&wrong, &b.device_key()).await.is_err());
    assert_eq!(a.devices().unwrap().len(), 2);
    let before = a.status().key_epoch.unwrap();
    a.remove_device_with_phrase(&phrase, &b.device_key()).await.unwrap();
    assert_eq!(a.devices().unwrap().len(), 1);
    assert!(a.status().key_epoch.unwrap() > before, "a new key it never gets");
    eventually("B erased itself", || async { b.status().key_epoch.is_none().then_some(()) }).await;
    assert!(a.all_devices().iter().any(|c| c.device == b.device_key()), "still listed among all devices");
}

/// With a lock, revealing a password needs an unlock, the person must confirm it, and the lock comes back after
/// the idle time. Listing stays possible.
#[tokio::test]
async fn the_lock_guards_secrets_until_the_person_confirms() {
    use hush_client::IpcReq;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = Config::new(dir.path(), Arc::new(MemoryKeyStore::new()));
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.mdns = false;
    cfg.clipboard = false;
    cfg.lock_after = Some(Duration::from_millis(400));
    let answer = Arc::new(AtomicBool::new(false));
    let asked = Arc::new(AtomicUsize::new(0));
    let (a2, q2) = (answer.clone(), asked.clone());
    let reasons = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let r2 = reasons.clone();
    cfg.presence = Some(Arc::new(move |reason: &str| {
        r2.lock().unwrap().push(reason.to_owned());
        q2.fetch_add(1, Ordering::SeqCst);
        a2.load(Ordering::SeqCst)
    }));
    let d = Daemon::start(cfg).await.unwrap();
    d.init().unwrap();
    d.vault_put(None, &entry("github", "hunter2")).unwrap();
    let ipc = |r: IpcReq| { let d = d.clone(); async move { hush_daemon::ipc::handle(&d, r).await } };

    assert!(d.status().locked);
    assert!(ipc(IpcReq::VaultList).await.is_ok(), "listing does not need an unlock");
    let err = ipc(IpcReq::VaultGet { query: "github".into() }).await.unwrap_err();
    assert!(err.to_string().starts_with(hush_client::LOCKED_ERROR), "{err}");
    // Exporting asks the person itself (and here the answer is no).
    assert!(ipc(IpcReq::VaultExport { passphrase: "a long passphrase".into() }).await.is_err());
    assert_eq!(asked.swap(0, Ordering::SeqCst), 1);

    // Cancelled: still locked.
    assert!(ipc(IpcReq::Unlock { reason: Some("reveal github".into()) }).await.is_err());
    assert!(d.status().locked);
    answer.store(true, Ordering::SeqCst);
    ipc(IpcReq::Unlock { reason: Some("reveal github".into()) }).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    let v = ipc(IpcReq::VaultGet { query: "github".into() }).await.unwrap();
    assert_eq!(v["password"], "hunter2");
    // Unlocking again while unlocked does not ask again.
    ipc(IpcReq::Unlock { reason: Some("reveal github".into()) }).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 2);

    // Idle: locks again. Lock locks at once.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(d.status().locked);
    ipc(IpcReq::Unlock { reason: Some("reveal github".into()) }).await.unwrap();
    // Exporting asks again, unlocked or not: it is confirmed one at a time, never by the idle grace (M14).
    let before = asked.load(Ordering::SeqCst);
    ipc(IpcReq::VaultExport { passphrase: "a long passphrase".into() }).await.unwrap();
    ipc(IpcReq::VaultExport { passphrase: "a long passphrase".into() }).await.unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), before + 2);
    assert!(reasons.lock().unwrap().iter().any(|r| r.contains("export")));
    assert!(ipc(IpcReq::VaultExport { passphrase: "short".into() }).await.is_err(), "the engine refuses short passphrases");
    ipc(IpcReq::Lock).await.unwrap();
    assert!(ipc(IpcReq::VaultCode { query: "github".into() }).await.unwrap_err().to_string().starts_with("locked"));
}

/// The joining device takes a grant only after the person says the approving device shows the same code. A
/// device that answers the join pretending to be one of ours cannot pull this one into its network unnoticed.
#[tokio::test]
async fn the_joining_device_waits_for_its_own_confirmation() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    a.init().unwrap();
    let code = b.join_start(vec![a.local_addr().unwrap()]).await.unwrap();
    eventually("pending on A", || async { (!a.pending().is_empty()).then_some(()) }).await;
    a.resolve_join(&code, true).unwrap();
    eventually("B sees the approval", || async { b.status().join_granted.then_some(()) }).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!b.initialized(), "approved there is not enough");
    assert_eq!(b.status().joining_code.as_deref(), Some(code.as_str()));
    b.join_confirm(true).unwrap();
    eventually("B joined", || async { b.initialized().then_some(()) }).await;
    assert!(b.status().joining_code.is_none() && !b.status().join_granted);

    // Saying the codes differ stops a join at once, even before the other side answers.
    let (c, _dc) = new_device("tablet").await;
    c.join_start(vec![a.local_addr().unwrap()]).await.unwrap();
    eventually("pending on A", || async { (!a.pending().is_empty()).then_some(()) }).await;
    c.join_confirm(false).unwrap();
    eventually("C stopped", || async { c.status().joining_code.is_none().then_some(()) }).await;
    assert!(!c.initialized());
    assert!(c.join_confirm(true).is_err(), "nothing to confirm any more");

    // Confirming before the approval also works: the grant is taken when it comes.
    let (e, _de) = new_device("desktop").await;
    let code = e.join_start(vec![a.local_addr().unwrap()]).await.unwrap();
    e.join_confirm(true).unwrap();
    assert!(e.status().join_confirmed);
    eventually("pending on A", || async { a.pending().iter().any(|p| p.0 == code).then_some(()) }).await;
    a.resolve_join(&code, true).unwrap();
    eventually("E joined", || async { e.initialized().then_some(()) }).await;
}

#[tokio::test]
async fn strangers_cannot_flood_the_join_list_or_send_large_messages() {
    use hush_core::identity::DeviceKey;
    use hush_daemon::join_commit;
    use hush_daemon::proto::{Req, Resp};

    let (a, _da) = new_device("laptop").await;
    a.init().unwrap();
    let them = a.device_key();

    // Requests from one address under fresh keys: only two wait at once.
    let mut answers = Vec::new();
    for i in 0..3u8 {
        let key = DeviceKey::generate();
        let rogue = hush_net::Node::bind("127.0.0.1:0".parse().unwrap(), &key, hush_net::policy_any()).unwrap();
        let peer = rogue.connect(a.local_addr().unwrap()).await.unwrap();
        let Resp::JoinNonce(_) = raw_request(&peer.conn, &Req::JoinBegin { name: format!("d{i}"), commit: join_commit(&key.public(), &them, &[i; 32]), enc: None }).await else {
            panic!("expected a nonce");
        };
        let conn = peer.conn.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let _keep = rogue;
            let _ = tx.send(raw_request(&conn, &Req::JoinReveal { nonce: [i; 32] }).await);
        });
        answers.push(rx);
        if i < 2 {
            let want = i as usize + 1;
            eventually("pending join", || async { (a.pending().len() == want).then_some(()) }).await;
        }
    }
    let third = tokio::time::timeout(Duration::from_secs(5), answers.pop().unwrap()).await.unwrap().unwrap();
    assert!(matches!(third, Resp::Err(ref e) if e.contains("this address")), "got {third:?}");
    assert_eq!(a.pending().len(), 2);

    // An oversized message from a stranger is refused before it is read: the stream gets no answer.
    let rogue = hush_net::Node::bind("127.0.0.1:0".parse().unwrap(), &DeviceKey::generate(), hush_net::policy_any()).unwrap();
    let peer = rogue.connect(a.local_addr().unwrap()).await.unwrap();
    let big = Req::JoinBegin { name: "x".repeat(1024 * 1024), commit: [0; 32], enc: None };
    let (mut s, mut r) = peer.conn.open_bi().await.unwrap();
    let _ = hush_net::frame::write_msg(&mut s, &big).await;
    let _ = s.finish();
    let got = tokio::time::timeout(Duration::from_secs(5), hush_net::frame::read_msg::<Resp>(&mut r)).await;
    assert!(!matches!(got, Ok(Ok(Resp::JoinNonce(_)))), "a 1 MB request must not be served");
}

#[tokio::test]
async fn two_devices_rotating_in_the_same_second_end_up_with_one_key() {
    let (a, _da) = new_device("laptop").await;
    let (b, _db) = new_device("phone").await;
    pair(&a, &b).await;
    eventually("connected", || async { (a.status().connected > 0 && b.status().connected > 0).then_some(()) }).await;
    // Back to back, before either hears of the other's: both pick the same epoch with different keys.
    let ea = a.rotate_vault_key().unwrap();
    let eb = b.rotate_vault_key().unwrap();
    let ia = a.vault_put(None, &entry("from-a", "pw-a")).unwrap();
    let ib = b.vault_put(None, &entry("from-b", "pw-b")).unwrap();
    eprintln!("epochs {ea} {eb}");
    // Whichever key wins, each device reads what the other wrote under the losing one.
    eventually("A reads B's entry", || async { a.vault_get(&ib).ok().flatten().filter(|e| e.password == "pw-b") }).await;
    eventually("B reads A's entry", || async { b.vault_get(&ia).ok().flatten().filter(|e| e.password == "pw-a") }).await;
    assert_eq!(a.status().key_epoch, b.status().key_epoch);
}
