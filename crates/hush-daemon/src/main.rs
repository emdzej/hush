//! `hushd`: the Hush background service.

use hush_daemon::{ipc, paths, Config, Daemon};
use hush_keystore::KeyStore;
use std::sync::Arc;

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("hushd [--data-dir DIR] [--name NAME] [--listen ADDR:PORT] [--profile NAME] [--no-mdns] [--no-clipboard] [--keystore file|os]");
        return;
    }
    let data_dir = arg(&args, "--data-dir").map(Into::into).unwrap_or_else(paths::default_data_dir);
    let profile = arg(&args, "--profile").unwrap_or_else(|| "default".into());

    // `--keystore file` forces the owner-only file store (development, CI, headless machines).
    let want_file = arg(&args, "--keystore").as_deref() == Some("file");
    let keystore: Arc<dyn KeyStore> = {
        #[cfg(target_os = "macos")]
        {
            if want_file {
                Arc::new(hush_keystore::FileKeyStore::new(data_dir.join("keys")).expect("create key directory"))
            } else {
                Arc::new(hush_keystore::macos::KeychainStore::new("app.hush"))
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = want_file;
            eprintln!("note: using a file-based key store; a native OS store is not implemented on this platform yet");
            Arc::new(hush_keystore::FileKeyStore::new(data_dir.join("keys")).expect("create key directory"))
        }
    };

    let mut cfg = Config::new(&data_dir, keystore);
    cfg.profile = profile;
    cfg.device_name = arg(&args, "--name").unwrap_or_else(|| std::env::var("HOSTNAME").or_else(|_| std::env::var("HOST")).unwrap_or_else(|_| "device".into()));
    cfg.listen = arg(&args, "--listen").map(|a| a.parse().expect("--listen expects ADDR:PORT")).unwrap_or_else(|| "0.0.0.0:4433".parse().unwrap());
    cfg.mdns = !args.iter().any(|a| a == "--no-mdns");
    cfg.clipboard = !args.iter().any(|a| a == "--no-clipboard");

    let d = match Daemon::start(cfg).await {
        Ok(d) => d,
        Err(e) => {
            eprintln!("hushd: cannot start: {e}");
            std::process::exit(1);
        }
    };
    let s = d.status();
    eprintln!("hushd: {} listening on {} ({})", s.device_name, s.listen, if s.initialized { "member of a network" } else { "no identity yet: run `hush init` or `hush join`" });

    let sock = paths::socket_path(&data_dir);
    tokio::select! {
        r = ipc::serve(d, &sock) => { if let Err(e) = r { eprintln!("hushd: control socket: {e}"); std::process::exit(1); } }
        _ = tokio::signal::ctrl_c() => { let _ = std::fs::remove_file(&sock); }
    }
}
