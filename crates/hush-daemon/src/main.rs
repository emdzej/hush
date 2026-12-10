//! `hushd`: the Hush background service.

use hush_daemon::{ipc, paths, Config, Daemon};
use hush_keystore::KeyStore;
use std::sync::Arc;

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1).cloned())
}

const USAGE: &str = "hushd [--data-dir DIR] [--name NAME] [--listen ADDR:PORT] [--profile NAME] [--no-mdns] [--no-clipboard] [--ble|--no-ble] [--keystore file|os] [--extra-socket PATH] [--backup-dir DIR|--no-backups] [--lock-after SECS|--no-lock]";
const WITH_VALUE: &[&str] = &["--data-dir", "--name", "--listen", "--profile", "--keystore", "--extra-socket", "--backup-dir", "--lock-after"];
const SWITCHES: &[&str] = &["--no-mdns", "--no-clipboard", "--ble", "--no-ble", "--no-backups", "--no-lock", "-h", "--help"];

/// Splits `--flag=value` into two arguments and refuses anything unknown. A misspelt or unsupported flag used to be
/// ignored, so `--data-dir=/tmp/x` quietly ran on (and created keys in) the real data folder.
fn parse_args(raw: impl IntoIterator<Item = String>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut raw = raw.into_iter();
    while let Some(a) = raw.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_owned(), Some(v.to_owned())),
            _ => (a, None),
        };
        if WITH_VALUE.contains(&flag.as_str()) {
            let v = inline.or_else(|| raw.next()).ok_or_else(|| format!("{flag} needs a value"))?;
            out.extend([flag, v]);
        } else if SWITCHES.contains(&flag.as_str()) {
            if inline.is_some() { return Err(format!("{flag} takes no value")); }
            out.push(flag);
        } else {
            return Err(format!("unknown argument {flag}"));
        }
    }
    Ok(out)
}

#[tokio::main]
async fn main() {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("hushd: {e}\nusage: {USAGE}");
            std::process::exit(2);
        }
    };
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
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
                // In the App Store app hushd runs in the app's sandbox (macOS sets APP_SANDBOX_CONTAINER_ID). Its
                // items get their own service name, so it never touches, or asks for, a Developer ID install's.
                let service = if std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some() { "pl.emdzej.hush" } else { "app.hush" };
                Arc::new(hush_keystore::macos::KeychainStore::new(service))
            }
        }
        #[cfg(target_os = "linux")]
        {
            let file_store = || -> Arc<dyn KeyStore> { Arc::new(hush_keystore::FileKeyStore::new(data_dir.join("keys")).expect("create key directory")) };
            let explicit_os = arg(&args, "--keystore").as_deref() == Some("os");
            // Keys already in the file store belong to an existing identity; switching stores
            // would orphan them, so keep the file store unless `--keystore os` is explicit.
            let has_file_keys = std::fs::read_dir(data_dir.join("keys")).map(|mut d| d.next().is_some()).unwrap_or(false);
            if want_file {
                file_store()
            } else if has_file_keys && !explicit_os {
                eprintln!("note: keys found in {}; keeping the file key store (use --keystore os on a fresh data dir for the Secret Service)", data_dir.join("keys").display());
                file_store()
            } else {
                // The Secret Service client is blocking: build it off the async threads.
                match tokio::task::spawn_blocking(|| hush_keystore::linux::SecretServiceStore::new("app.hush")).await.expect("key store task") {
                    Ok(s) => Arc::new(s),
                    Err(e) => {
                        eprintln!("note: no usable Secret Service ({e}); using the owner-only file key store");
                        file_store()
                    }
                }
            }
        }
        #[cfg(windows)]
        {
            // DPAPI needs nothing installed, so it is used even with `--keystore file`; it reads
            // the plain files older versions wrote and rewrites them protected (M8).
            let _ = want_file;
            Arc::new(hush_keystore::windows::DpapiStore::new(data_dir.join("keys")).expect("create key directory"))
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        {
            let _ = want_file;
            eprintln!("note: using a file-based key store; a native OS store is not implemented on this platform yet");
            Arc::new(hush_keystore::FileKeyStore::new(data_dir.join("keys")).expect("create key directory"))
        }
    };

    let mut cfg = Config::new(&data_dir, keystore);
    cfg.profile = profile;
    cfg.device_name = arg(&args, "--name").unwrap_or_else(system_device_name);
    cfg.listen = arg(&args, "--listen").map(|a| a.parse().expect("--listen expects ADDR:PORT")).unwrap_or_else(|| "0.0.0.0:4433".parse().unwrap());
    // Daily backups only the recovery phrase opens. By default inside the data folder, which needs no permission
    // prompt and which system backups (Time Machine and the like) cover; the settings can point it elsewhere.
    cfg.backup_dir = if args.iter().any(|a| a == "--no-backups") { None } else { Some(arg(&args, "--backup-dir").map(std::path::PathBuf::from).unwrap_or_else(|| data_dir.join("backups"))) };
    cfg.mdns = !args.iter().any(|a| a == "--no-mdns");
    cfg.clipboard = !args.iter().any(|a| a == "--no-clipboard");
    // Bluetooth: on by default. On macOS only inside Hush.app, whose Info.plist explains the permission (macOS ends
    // a process that touches Bluetooth without one); a bare hushd needs --ble.
    let in_app_bundle = std::env::current_exe().map(|p| p.to_string_lossy().contains(".app/Contents/MacOS/")).unwrap_or(false);
    // Lock after 5 minutes without a sensitive request; unlocking asks for Touch ID or the login password (macOS),
    // Windows Hello (Windows) or the user's password through polkit (Linux). Where the machine has no such means
    // (no Hello set up, the polkit action not installed), hushd says so and does not lock (H2, H6).
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if !args.iter().any(|a| a == "--no-lock") && !hush_daemon::presence::available() {
        eprintln!("hushd: no way to confirm it is you on this machine (Windows Hello not set up, or the polkit action not installed): passwords stay unlocked");
    }
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    if !args.iter().any(|a| a == "--no-lock") && hush_daemon::presence::available() {
        let secs = arg(&args, "--lock-after").map(|s| s.parse::<u64>().expect("--lock-after expects seconds")).unwrap_or(300);
        cfg.lock_after = Some(std::time::Duration::from_secs(secs.max(10)));
        cfg.presence = Some(std::sync::Arc::new(hush_daemon::presence::verify));
    }
    cfg.ble = if args.iter().any(|a| a == "--no-ble") { false } else { args.iter().any(|a| a == "--ble") || !cfg!(target_os = "macos") || in_app_bundle };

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
    // A second control socket, e.g. inside a macOS App Group container so the app's sandboxed extensions
    // (AutoFill, Share) can reach hushd. Same protocol and the same owner-only permissions.
    let extra = arg(&args, "--extra-socket").map(std::path::PathBuf::from);
    if let Some(p) = extra.clone() {
        let d2 = d.clone();
        tokio::spawn(async move {
            if let Err(e) = ipc::serve(d2, &p).await { eprintln!("hushd: extra control socket {}: {e}", p.display()); }
        });
    }
    tokio::select! {
        r = ipc::serve(d, &sock) => { if let Err(e) = r { eprintln!("hushd: control socket: {e}"); std::process::exit(1); } }
        _ = tokio::signal::ctrl_c() => {
            let _ = std::fs::remove_file(&sock);
            if let Some(p) = &extra { let _ = std::fs::remove_file(p); }
        }
    }
}

/// The name the user gave this machine ("Michał's MacBook Pro"), falling back to the host name.
fn system_device_name() -> String {
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd).args(args).output().ok().filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).filter(|s| !s.is_empty())
    };
    let pick = if cfg!(target_os = "macos") {
        run("/usr/sbin/scutil", &["--get", "ComputerName"])
    } else if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        // systemd's "pretty" name if set, else the host name.
        run("hostnamectl", &["--pretty"]).or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()))
    };
    pick.or_else(|| std::env::var("HOSTNAME").ok()).or_else(|| std::env::var("HOST").ok()).unwrap_or_else(|| "device".into())
}

#[cfg(test)]
mod tests {
    use super::parse_args;
    fn p(a: &[&str]) -> Result<Vec<String>, String> { parse_args(a.iter().map(|s| s.to_string())) }

    #[test]
    fn equals_form_is_the_same_as_two_arguments() {
        assert_eq!(p(&["--data-dir=/tmp/x", "--no-mdns"]).unwrap(), ["--data-dir", "/tmp/x", "--no-mdns"]);
        assert_eq!(p(&["--data-dir", "/tmp/x"]).unwrap(), ["--data-dir", "/tmp/x"]);
        assert_eq!(p(&["--name=a=b"]).unwrap(), ["--name", "a=b"]);
    }

    #[test]
    fn unknown_or_incomplete_arguments_are_refused() {
        assert!(p(&["--datadir", "/tmp/x"]).is_err());
        assert!(p(&["--data-dir"]).is_err());
        assert!(p(&["--no-mdns=1"]).is_err());
        assert!(p(&["stray"]).is_err());
    }
}
