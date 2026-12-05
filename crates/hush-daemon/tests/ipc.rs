//! The local control channel works end to end on every platform (Unix socket, Windows named pipe).

use hush_daemon::ipc::{call, serve, IpcReq};
use hush_daemon::{paths, Config, Daemon};
use hush_keystore::MemoryKeyStore;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn cli_talks_to_the_daemon_over_the_local_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = Config::new(dir.path(), Arc::new(MemoryKeyStore::new()));
    cfg.listen = "127.0.0.1:0".parse().unwrap();
    cfg.device_name = "ipc-test".into();
    cfg.mdns = false;
    cfg.clipboard = false;
    let d = Daemon::start(cfg).await.unwrap();
    let sock = paths::socket_path(dir.path());
    let server = tokio::spawn({
        let (d, sock) = (d.clone(), sock.clone());
        async move { serve(d, &sock).await }
    });

    // Wait for the channel to come up.
    let mut status = None;
    for _ in 0..50 {
        if let Ok(v) = call(&sock, &IpcReq::Status).await {
            status = Some(v);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let status = status.expect("the local channel never came up");
    assert_eq!(status["device_name"], "ipc-test");
    assert_eq!(status["initialized"], false);

    // A real round trip: create an identity, store and read a password through the channel.
    let init = call(&sock, &IpcReq::Init { name: Some("Michał".into()) }).await.unwrap();
    let st = call(&sock, &IpcReq::Status).await.unwrap();
    assert_eq!(st["identity_name"], "Michał");
    call(&sock, &IpcReq::SetIdentityName { name: "Family".into() }).await.unwrap();
    assert_eq!(call(&sock, &IpcReq::Status).await.unwrap()["identity_name"], "Family");
    assert_eq!(init["phrase"].as_str().unwrap().split_whitespace().count(), 24);
    let entry = hush_daemon::ipc::EntryDto { title: "Example".into(), url: "https://example.com".into(), username: "me".into(), password: "pw!".into(), notes: String::new(), otp: String::new(), wifi: None };
    call(&sock, &IpcReq::VaultAdd { entry }).await.unwrap();
    let got = call(&sock, &IpcReq::VaultGet { query: "exam".into() }).await.unwrap();
    assert_eq!(got["password"], "pw!");

    // Editing replaces the entry in place: same id, new content, and the old password is gone.
    let edited = hush_daemon::ipc::EntryDto { title: "Example (edited)".into(), url: "https://example.com".into(), username: "me2".into(), password: "pw2".into(), notes: "n".into(), otp: "otpauth://totp/Example:me2?secret=JBSWY3DPEHPK3PXP".into(), wifi: None };
    let upd = call(&sock, &IpcReq::VaultUpdate { query: "exam".into(), entry: edited }).await.unwrap();
    let list = call(&sock, &IpcReq::VaultList).await.unwrap();
    assert_eq!(list[0]["has_otp"], true);
    let code = call(&sock, &IpcReq::VaultCode { query: "exam".into() }).await.unwrap();
    assert_eq!(code["code"].as_str().unwrap().len(), 6);
    assert!((1..=30).contains(&code["remaining"].as_u64().unwrap()));
    let bad = hush_daemon::ipc::EntryDto { title: "Bad".into(), url: String::new(), username: String::new(), password: "x".into(), notes: String::new(), otp: "nope!".into(), wifi: None };
    assert!(call(&sock, &IpcReq::VaultAdd { entry: bad }).await.is_err(), "an unreadable setup is refused, not stored");
    assert_eq!(list.as_array().unwrap().len(), 1, "an edit must not create a second entry");
    assert_eq!(list[0]["id"], upd["id"]);
    let got = call(&sock, &IpcReq::VaultGet { query: "exam".into() }).await.unwrap();
    assert_eq!((got["title"].as_str().unwrap(), got["password"].as_str().unwrap()), ("Example (edited)", "pw2"));

    // A Wi-Fi network: checked like joining would, titled by its name, shared as a WIFI: QR code.
    let wifi = |ssid: &str, sec: &str, pw: &str| hush_daemon::ipc::EntryDto {
        title: String::new(), url: String::new(), username: String::new(), password: pw.into(), notes: String::new(), otp: String::new(),
        wifi: Some(hush_client::WifiDto { ssid: ssid.into(), security: sec.into(), hidden: true }),
    };
    assert!(call(&sock, &IpcReq::VaultAdd { entry: wifi("Home;5G", "wpa", "short") }).await.is_err(), "a WPA password under 8 characters is refused");
    assert!(call(&sock, &IpcReq::VaultAdd { entry: wifi("Home;5G", "bogus", "hunter222") }).await.is_err());
    call(&sock, &IpcReq::VaultAdd { entry: wifi("Home;5G", "wpa2", "hunter222") }).await.unwrap();
    let list = call(&sock, &IpcReq::VaultList).await.unwrap();
    let net = list.as_array().unwrap().iter().find(|e| e["wifi"] == true).expect("the network is listed as Wi-Fi");
    assert_eq!(net["title"], "Home;5G");
    let got = call(&sock, &IpcReq::VaultGet { query: "home".into() }).await.unwrap();
    assert_eq!((got["wifi"]["ssid"].as_str(), got["wifi"]["security"].as_str(), got["wifi"]["hidden"].as_bool()), (Some("Home;5G"), Some("wpa"), Some(true)));
    let share = call(&sock, &IpcReq::VaultWifi { query: "home".into() }).await.unwrap();
    assert_eq!(share["qr"], r"WIFI:T:WPA;S:Home\;5G;P:hunter222;H:true;;");
    let n = share["qr_size"].as_u64().unwrap() as usize;
    assert_eq!(share["qr_modules"].as_str().unwrap().len(), n * n);
    assert!(call(&sock, &IpcReq::VaultWifi { query: "exam".into() }).await.is_err(), "a login has no Wi-Fi code");
    let parsed = call(&sock, &IpcReq::WifiParse { text: share["qr"].as_str().unwrap().into() }).await.unwrap();
    assert_eq!((parsed["ssid"].as_str(), parsed["password"].as_str()), (Some("Home;5G"), Some("hunter222")));
    assert!(call(&sock, &IpcReq::WifiParse { text: "otpauth://totp/x".into() }).await.is_err());

    // Errors come back as errors, not hangs.
    let err = call(&sock, &IpcReq::VaultGet { query: "nothing-like-this".into() }).await.unwrap_err();
    assert!(err.to_string().contains("no entry"), "{err}");
    server.abort();
}
