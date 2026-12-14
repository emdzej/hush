//! `hush`: control a running `hushd`.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use clap::{Parser, Subcommand};
use hush_daemon::ipc::{call, EntryDto, IpcReq};
use hush_daemon::paths;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "hush", version, about = "Copy here. Paste there. Tell no one.")]
struct Cli {
    /// Data directory of the hushd to talk to.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// Print raw JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show this device and its network.
    Status,
    /// Create a new identity on this device (prints the recovery phrase once).
    Init {
        /// A name for the identity, shown to devices that join it (e.g. your name).
        #[arg(long)]
        name: Option<String>,
        /// Refused: the words go on paper, not in a file that can be copied or synced unnoticed (L11).
        #[arg(long, value_name = "FILE", hide = true)]
        save: Option<std::path::PathBuf>,
    },
    /// Rebuild your identity from the 24-word recovery phrase on a fresh device (prompts for it).
    /// Your other devices let it back in when it reaches them; if none is left, use `hush restore-backup`.
    Restore {
        /// Name the identity again (names are not part of the phrase).
        #[arg(long)]
        name: Option<String>,
    },
    /// Write a backup of your passwords that only the recovery phrase opens (to FILE, or the backup folder).
    Backup { file: Option<std::path::PathBuf> },
    /// Choose the folder for automatic daily backups (a full path), or `off`.
    BackupDir { dir: String },
    /// Bring your passwords back from a backup file (prompts for the recovery phrase). On a fresh device this
    /// also restores your identity.
    RestoreBackup { file: std::path::PathBuf },
    /// Lock hushd now: passwords stay hidden until you confirm it is you again.
    Lock,
    /// Rename this identity; every device picks up the new name.
    Rename { name: String },
    /// List the devices in this identity.
    Devices,
    /// Remove a device from this network (by name or key prefix). New passwords get a key it never sees, and it
    /// erases its passwords and clips when it next comes online.
    Remove {
        device: String,
        /// Sign the removal with the recovery phrase (prompts for it). Use this when two devices removed each
        /// other, for instance a stolen one removed yours back: the phrase settles it.
        #[arg(long)]
        with_phrase: bool,
    },
    /// List devices in this identity and whether they are connected.
    Peers,
    /// List Hush devices seen on the local network.
    Discover,
    /// Dial a device by address when discovery is unavailable (e.g. over a tailnet).
    #[command(subcommand)]
    Peer(PeerCmd),
    /// Wi-Fi networks in the vault: add, share as a QR code, join, import the ones this computer knows.
    #[command(subcommand)]
    Wifi(WifiCmd),
    /// Ask a device to let this one join its identity (address, or a name from `hush discover`).
    Join { target: String },
    /// While joining: say whether the other device shows the same code as this one. The join finishes only after
    /// `yes`; `no` stops it. (`hush join` asks this itself when run in a terminal.)
    Confirm {
        #[arg(value_parser = ["yes", "no"])]
        answer: String,
    },
    /// Devices waiting for you to approve.
    Pending,
    /// Approve a pending device after checking the code matches on both screens.
    Approve { code: String },
    /// Refuse a pending device.
    Deny { code: String },
    /// Send text (argument, or stdin) or a file (--file) to your other devices.
    Send {
        text: Option<String>,
        /// Send this file (an image or any other file, up to the size limit).
        #[arg(short, long)]
        file: Option<PathBuf>,
    },
    /// Send a secret: no preview, expires in 60 seconds. Typed at the prompt or piped on standard input.
    Secret {
        /// Refused: a secret on the command line ends up in the shell history and the process list.
        #[arg(hide = true)]
        text: Option<String>,
    },
    /// List recent clips from all devices.
    Clips {
        #[arg(short, default_value_t = 20)]
        n: usize,
    },
    /// Print a clip (the newest by default; fetched from the other device if needed).
    Paste {
        /// Clip id prefix from `hush clips`.
        id: Option<String>,
        /// Skip clips copied on this device.
        #[arg(long)]
        remote: bool,
        /// Choose the Nth newest instead (0 = newest).
        #[arg(short = 'i', long)]
        index: Option<usize>,
        /// Also put it on this device's clipboard (text and images).
        #[arg(long)]
        copy: bool,
        /// Write the content to this file instead of printing it. Needed for images and files.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Keep a clip beyond the retention period.
    Pin { id: String },
    Unpin { id: String },
    /// Stop recording local copies (for sensitive work).
    Pause,
    Resume,
    /// Show the first characters of text clips to your other devices as soon as you copy (off by default).
    Previews {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// How long clips are kept and how many at most. Without options, show the current setting.
    Keep {
        /// For how long, e.g. 10m, 1h, 24h (at most 24h). Also how long the clips you copy last on your other devices.
        #[arg(long = "for", value_name = "DURATION")]
        duration: Option<String>,
        /// The most clips kept, or "none" for no limit. Pinned clips do not count.
        #[arg(long, value_name = "N|none")]
        max: Option<String>,
    },
    /// Passwords.
    #[command(subcommand)]
    Vault(VaultCmd),
    /// Stop hushd.
    Quit,
}

#[derive(Subcommand)]
enum PeerCmd {
    Add { addr: String },
}

#[derive(Subcommand)]
enum WifiCmd {
    /// List the Wi-Fi networks in the vault.
    List,
    /// Add a network. The password is prompted for, never taken from arguments.
    Add {
        ssid: String,
        /// wpa (WPA/WPA2/WPA3), wep or none.
        #[arg(long, default_value = "wpa")]
        security: String,
        /// The network does not broadcast its name.
        #[arg(long)]
        hidden: bool,
        /// A label for the entry; the network name by default.
        #[arg(long, default_value = "")]
        title: String,
    },
    /// Show a network's QR code: point a phone's camera at it to join.
    Qr { query: String },
    /// Connect this computer to a network from the vault.
    Join { query: String },
    /// Save the networks this computer knows (with their passwords) into the vault. On macOS, name one network:
    /// the system asks for your password to read it.
    Import { ssid: Option<String> },
}

#[derive(Subcommand)]
enum VaultCmd {
    List,
    /// Show an entry (id prefix, or a unique title/url/username match).
    Get {
        query: String,
        /// Print only the password.
        #[arg(short, long)]
        password: bool,
        /// Print only the username.
        #[arg(short, long)]
        user: bool,
        /// Print only the value of the extra field with this label.
        #[arg(long, value_name = "LABEL")]
        field: Option<String>,
    },
    /// Add an entry. The password is prompted for (Enter for none), never taken from arguments.
    Add {
        title: String,
        #[arg(long, default_value = "")]
        url: String,
        #[arg(long, default_value = "")]
        user: String,
        #[arg(long, default_value = "")]
        notes: String,
        /// Also prompt for a one-time-code setup (the otpauth:// link or the secret the site shows).
        #[arg(long)]
        otp: bool,
        /// An extra field that is not secret, as LABEL=VALUE (e.g. "Access key ID=AKIA..."). Repeat for more.
        #[arg(long = "field", value_name = "LABEL=VALUE")]
        fields: Vec<String>,
        /// An extra secret field: its value is prompted for, never taken from arguments. Repeat for more.
        #[arg(long = "secret-field", value_name = "LABEL")]
        secret_fields: Vec<String>,
    },
    /// Set or remove one extra field of an entry. The value is prompted for (hidden when --secret).
    Field {
        query: String,
        label: String,
        /// Mask the value and handle it like a password.
        #[arg(long)]
        secret: bool,
        /// Remove the field instead.
        #[arg(long)]
        rm: bool,
    },
    Rm { query: String },
    /// Print a login's current one-time code and how many seconds it stays valid.
    Code { query: String },
    /// Set (prompted, never from arguments) or remove a login's one-time-code setup.
    Otp {
        query: String,
        #[arg(long)]
        clear: bool,
    },
    /// Import an Apple Passwords (or compatible) CSV export. Delete the file afterwards.
    Import { file: PathBuf },
    /// Write an encrypted export (prompts for a passphrase).
    Export { file: PathBuf },
    /// Read an encrypted export made by `hush vault export`.
    ImportEncrypted { file: PathBuf },
}

/// A secret typed at a prompt, or one line read from standard input when that is not a terminal (scripts). Never
/// from the command line or the environment, where other processes and the shell history can see it.
fn passphrase(prompt: &str, confirm: bool) -> Result<String, String> {
    if std::env::var_os("HUSH_PASSPHRASE").is_some() {
        return Err("HUSH_PASSPHRASE is no longer read (the environment is visible to other processes); type it at the prompt or pipe it on standard input".into());
    }
    let p = if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        let p = rpassword::prompt_password(prompt).map_err(|e| e.to_string())?;
        if confirm && rpassword::prompt_password("Repeat: ").map_err(|e| e.to_string())? != p {
            return Err("the two entries differ".into());
        }
        p
    } else {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
        line.trim_end_matches(['\n', '\r']).to_owned()
    };
    if p.is_empty() {
        return Err("empty passphrase".into());
    }
    Ok(p)
}

fn text_arg(t: Option<String>) -> Result<String, String> {
    match t {
        Some(t) => Ok(t),
        None => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
            Ok(s.trim_end_matches('\n').to_owned())
        }
    }
}

fn mime_for(path: &std::path::Path) -> String {
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("tif") | Some("tiff") => "image/tiff",
        Some("pdf") => "application/pdf",
        Some("txt") | Some("md") => "text/plain",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
    .to_owned()
}

fn human(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1048575 => format!("{:.1} KB", n as f64 / 1024.0),
        _ => format!("{:.1} MB", n as f64 / 1048576.0),
    }
}

fn ago(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let s = now.saturating_sub(ms) / 1000;
    match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        _ => format!("{}h ago", s / 3600),
    }
}

/// Two rows of modules per line with half blocks, dark on light, and a quiet zone so phones can read it.
fn terminal_qr(n: usize, bits: &[bool]) -> String {
    let dark = |x: isize, y: isize| x >= 0 && y >= 0 && (x as usize) < n && (y as usize) < n && bits[y as usize * n + x as usize];
    let q = 2isize;
    let mut out = String::new();
    let mut y = -q;
    while y < n as isize + q {
        for x in -q..n as isize + q {
            out.push(match (dark(x, y), dark(x, y + 1)) {
                (false, false) => '█',
                (true, false) => '▄',
                (false, true) => '▀',
                (true, true) => ' ',
            });
        }
        out.push('\n');
        y += 2;
    }
    out
}

/// A string field made safe to print: names, previews and titles come from other devices (or from mDNS, from any
/// device on the network), and a control character there could drive the terminal. Shown as U+FFFD instead.
fn s(v: &Value, k: &str) -> String {
    shown(v[k].as_str().unwrap_or(""))
}

fn shown(t: &str) -> String {
    t.chars().map(|c| if c.is_control() && c != '\n' && c != '\t' { '\u{FFFD}' } else { c }).collect()
}

/// The exact value, for output meant to be piped (`hush vault get --password`).
fn raw(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_owned()
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli).await {
        eprintln!("hush: {e}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<(), String> {
    let sock = paths::socket_path(&cli.data_dir.clone().unwrap_or_else(paths::default_data_dir));
    let rpc = |req: IpcReq| {
        let sock = sock.clone();
        async move {
            // Locked: hushd asks the person to confirm (Touch ID or the login password), then the request goes again.
            let again = serde_json::to_value(&req).ok();
            match call(&sock, &req).await {
                Err(e) if e.is_locked() => {
                    eprintln!("hush: confirm it is you to continue");
                    call(&sock, &IpcReq::Unlock { reason: Some("unlock your passwords for the hush command".into()) }).await.map_err(|e| e.to_string())?;
                    let req: IpcReq = serde_json::from_value(again.ok_or("cannot repeat the request")?).map_err(|e| e.to_string())?;
                    call(&sock, &req).await.map_err(|e| e.to_string())
                }
                r => r.map_err(|e| e.to_string()),
            }
        }
    };
    let json = cli.json;
    let out = |v: &Value| println!("{}", serde_json::to_string_pretty(v).unwrap());

    match cli.cmd {
        Cmd::Status => {
            let v = rpc(IpcReq::Status).await?;
            if json { return Ok(out(&v)); }
            println!("{} ({})", s(&v, "device_name"), &s(&v, "device_key")[..16]);
            match v["net_id"].as_str() {
                Some(n) => match v["identity_name"].as_str() {
                    Some(idn) => println!("identity \"{idn}\" (network {n}): {} devices, {} connected", v["devices"], v["connected"]),
                    None => println!("network {n}: {} devices, {} connected", v["devices"], v["connected"]),
                },
                None => match v["joining_code"].as_str() {
                    Some(c) => println!("joining: waiting for approval, code {c}"),
                    None => println!("no identity yet: run `hush init` or `hush join <device>`"),
                },
            }
            println!("listening on {}", s(&v, "listen"));
            if v["pending_joins"].as_u64().unwrap_or(0) > 0 {
                println!("{} device(s) waiting for approval: `hush pending`", v["pending_joins"]);
            }
            if v["revoked"].as_bool() == Some(true) {
                println!("this device was removed from its identity");
            }
            if v["removal_conflict"].as_bool() == Some(true) {
                println!("two of your devices removed each other. Remove the one you no longer trust with\n`hush remove <device> --with-phrase`: the recovery phrase settles it.");
            }
            match (v["backup_dir"].as_str(), v["last_backup_ms"].as_u64()) {
                (Some(dir), Some(_)) => println!("backups: {dir}"),
                (Some(dir), None) => println!("backups: {dir} (none written yet)"),
                (None, _) => println!("automatic backups are off (`hush backup-dir <folder>`)"),
            }
        }
        Cmd::Init { name, save } => {
            if save.is_some() {
                return Err("hush no longer writes the recovery words to a file: a file can be copied or synced without you noticing. Run `hush init` and write the words on paper".into());
            }
            let v = rpc(IpcReq::Init { name }).await?;
            let words: Vec<_> = s(&v, "phrase").split_whitespace().map(str::to_owned).collect();
            if json { return Ok(out(&v)); }
            println!("Identity created. Write down this recovery phrase and keep it safe.\nIt is shown only once, and nobody can recover your data without it.\n");
            for (i, w) in words.chunks(4).enumerate() {
                println!("  {}", w.iter().enumerate().map(|(j, w)| format!("{:>2}. {:<10}", i * 4 + j + 1, w)).collect::<String>());
            }
        }
        Cmd::Lock => {
            rpc(IpcReq::Lock).await?;
            println!("locked");
        }
        Cmd::Rename { name } => {
            rpc(IpcReq::SetIdentityName { name }).await?;
            println!("renamed; your other devices pick it up when they next connect");
        }
        Cmd::Restore { name } => {
            let phrase = passphrase("Recovery phrase (24 words): ", false)?;
            rpc(IpcReq::Restore { phrase, name }).await?;
            println!("identity restored. Your other devices let this one back in when it reaches them (they need to be\non the same network, or added with `hush peer add`). If none is left: `hush restore-backup <file>`.");
        }
        Cmd::Backup { file } => {
            let path = match file {
                Some(f) => Some(std::path::absolute(&f).map_err(|e| e.to_string())?.display().to_string()),
                None => None,
            };
            let r = rpc(IpcReq::BackupNow { path }).await?;
            println!("wrote {}\nOnly your recovery phrase opens it.", s(&r, "path"));
        }
        Cmd::BackupDir { dir } => {
            let path = if dir == "off" { None } else { Some(std::path::absolute(&dir).map_err(|e| e.to_string())?.display().to_string()) };
            let off = path.is_none();
            rpc(IpcReq::BackupDir { path }).await?;
            println!("{}", if off { "automatic backups are off" } else { "automatic backups go there from now on" });
        }
        Cmd::RestoreBackup { file } => {
            let data = tokio::fs::read(&file).await.map_err(|e| format!("{}: {e}", file.display()))?;
            let phrase = passphrase("Recovery phrase (24 words): ", false)?;
            let r = rpc(IpcReq::RestoreBackup { phrase, data: B64.encode(data) }).await?;
            println!("brought back {} entries", r["restored"]);
        }
        Cmd::Devices => {
            let v = rpc(IpcReq::Devices).await?;
            if json { return Ok(out(&v)); }
            for d in v.as_array().unwrap() {
                println!("{:<20} {}{}", s(d, "name"), &s(d, "key")[..16], if d["this"].as_bool() == Some(true) { "  (this device)" } else { "" });
            }
        }
        Cmd::Remove { device, with_phrase } => {
            let phrase = if with_phrase { Some(passphrase("Recovery phrase (24 words): ", false)?) } else { None };
            rpc(IpcReq::DeviceRemove { target: device, phrase }).await?;
            println!("removed. New passwords use a key it never gets, and it erases its passwords and clips when it next\ncomes online. A device in someone else's hands may not: change the passwords that matter.");
        }
        Cmd::Peers => {
            let v = rpc(IpcReq::Peers).await?;
            if json { return Ok(out(&v)); }
            if v.as_array().unwrap().is_empty() { println!("no other devices yet"); }
            for d in v.as_array().unwrap() {
                let addrs: Vec<_> = d["addrs"].as_array().unwrap().iter().filter_map(|a| a.as_str()).collect();
                println!("{:<20} {:<10} {}", s(d, "name"), if d["connected"].as_bool() == Some(true) { "connected" } else { "offline" }, addrs.join(", "));
            }
        }
        Cmd::Discover => {
            let v = rpc(IpcReq::Discovered).await?;
            if json { return Ok(out(&v)); }
            if v.as_array().unwrap().is_empty() { println!("no Hush devices seen on this network"); }
            for d in v.as_array().unwrap() {
                let idn = d["identity_name"].as_str().filter(|n| !n.is_empty()).map(|n| format!("\"{n}\" ")).unwrap_or_default();
                let net = if d["ours"].as_bool() == Some(true) { format!("{idn}your network") } else if s(d, "net").is_empty() { "no identity yet".into() } else { format!("{idn}network {}", s(d, "net")) };
                println!("{:<20} {}  {}", s(d, "name"), &s(d, "key")[..16], net);
            }
        }
        Cmd::Peer(PeerCmd::Add { addr }) => { rpc(IpcReq::PeerAdd { addr }).await?; println!("added; hushd will connect when it is reachable"); }
        Cmd::Join { target } => {
            let v = rpc(IpcReq::Join { target }).await?;
            if json { return Ok(out(&v)); }
            let code = s(&v, "code");
            println!("This device shows the code\n\n    {code}\n\nThe other device shows a code too. Approve there only if it is this one.");
            if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                println!("Then confirm here: `hush confirm yes` (or `hush confirm no`).");
                return Ok(());
            }
            let same = loop {
                eprint!("Does the other device show {code}? [yes/no] ");
                let mut line = String::new();
                if std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())? == 0 { break false; }
                match line.trim().to_lowercase().as_str() {
                    "y" | "yes" => break true,
                    "n" | "no" => break false,
                    _ => {}
                }
            };
            rpc(IpcReq::JoinConfirm { same_code: same }).await?;
            if !same {
                println!("join cancelled. If a code appeared that you did not expect, another device may be posing as yours.");
                return Ok(());
            }
            println!("waiting for approval on the other device...");
            for _ in 0..600 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                let st = rpc(IpcReq::Status).await?;
                if st["initialized"].as_bool() == Some(true) { println!("joined"); return Ok(()); }
                if st["joining_code"].is_null() { return Err("the join ended without joining (denied or timed out)".into()); }
            }
            return Err("timed out waiting for approval".into());
        }
        Cmd::Confirm { answer } => {
            rpc(IpcReq::JoinConfirm { same_code: answer == "yes" }).await?;
            println!("{}", if answer == "yes" { "confirmed; the join finishes once the other device approves" } else { "join cancelled" });
        }
        Cmd::Pending => {
            let v = rpc(IpcReq::Pending).await?;
            if json { return Ok(out(&v)); }
            if v.as_array().unwrap().is_empty() { println!("nothing waiting"); }
            for p in v.as_array().unwrap() {
                println!("{}  {}  ({})\n  approve only if this exact code is shown on that device: hush approve \"{}\"", s(p, "code"), s(p, "name"), &s(p, "key")[..16], s(p, "code"));
            }
        }
        Cmd::Approve { code } => { rpc(IpcReq::Approve { code }).await?; println!("approved"); }
        Cmd::Deny { code } => { rpc(IpcReq::Deny { code }).await?; println!("denied"); }
        Cmd::Send { text, file } => {
            let (data, mime, name) = match file {
                Some(path) => {
                    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("{}: {e}", path.display()))?;
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                    (bytes, mime_for(&path), name)
                }
                None => (text_arg(text)?.into_bytes(), "text/plain".to_owned(), None),
            };
            let v = rpc(IpcReq::ClipSend { data: B64.encode(data), mime, name, concealed: false }).await?;
            if json { return Ok(out(&v)); }
            println!("sent {}", &s(&v, "id")[..8]);
        }
        Cmd::Secret { text } => {
            if text.is_some() {
                return Err("a secret on the command line is visible to other programs and kept in your shell history; run `hush secret` and type it, or pipe it in".into());
            }
            let t = passphrase("Secret: ", false)?;
            rpc(IpcReq::ClipSend { data: B64.encode(t), mime: "text/plain".into(), name: None, concealed: true }).await?;
            println!("sent; it expires in 60 seconds and has no preview");
        }
        Cmd::Clips { n } => {
            let v = rpc(IpcReq::ClipList { limit: n }).await?;
            if json { return Ok(out(&v)); }
            if v.as_array().unwrap().is_empty() { println!("no clips in the last 24 hours"); }
            for c in v.as_array().unwrap() {
                let size = human(c["size"].as_u64().unwrap_or(0));
                let snippet = match (c["name"].as_str(), c["snippet"].as_str()) {
                    (Some(n), _) => format!("{} ({}, {size})", shown(n), s(c, "mime")),
                    (None, Some(t)) => shown(&t.replace('\n', " ")),
                    _ => format!("({}, {size})", s(c, "mime")),
                };
                let state = if c["cached"].as_bool() == Some(true) { "" } else if c["online"].as_bool() == Some(true) { "  [on demand]" } else { "  [device offline]" };
                println!("{}  {:<8} {:<14} {}{}{}", &s(c, "id")[..8], ago(c["created_ms"].as_u64().unwrap_or(0)), s(c, "origin_name"), snippet.chars().take(60).collect::<String>(), state, if c["pinned"].as_bool() == Some(true) { "  *" } else { "" });
            }
        }
        Cmd::Paste { id, remote, index, copy, output } => {
            let v = rpc(IpcReq::ClipGet { id, index, remote_only: remote, copy }).await?;
            let bytes = B64.decode(s(&v, "data")).map_err(|e| e.to_string())?;
            let mime = s(&v, "mime");
            if json {
                let mut v = v.clone();
                v["data"] = Value::Null; // never dump content into JSON output
                return Ok(out(&v));
            }
            if let Some(path) = output {
                tokio::fs::write(&path, &bytes).await.map_err(|e| format!("{}: {e}", path.display()))?;
                println!("wrote {} bytes to {}", bytes.len(), path.display());
            } else if !mime.starts_with("text/") && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                let name = shown(v["name"].as_str().unwrap_or("clip"));
                return Err(format!("{name} is {mime} ({} bytes); use `-o FILE` to save it", bytes.len()));
            } else {
                std::io::stdout().write_all(&bytes).map_err(|e| e.to_string())?;
                if std::io::IsTerminal::is_terminal(&std::io::stdout()) { println!(); }
            }
        }
        Cmd::Pin { id } => { rpc(IpcReq::ClipPin { id, pinned: true }).await?; println!("pinned"); }
        Cmd::Unpin { id } => { rpc(IpcReq::ClipPin { id, pinned: false }).await?; println!("unpinned"); }
        Cmd::Pause => { rpc(IpcReq::Pause { paused: true }).await?; println!("not recording local copies"); }
        Cmd::Resume => { rpc(IpcReq::Pause { paused: false }).await?; println!("recording local copies"); }
        Cmd::Previews { state } => {
            let on = state == "on";
            rpc(IpcReq::Previews { on }).await?;
            println!("{}", if on { "text clips are announced with their first 80 characters" } else { "text clips are announced without a preview" });
        }
        Cmd::Keep { duration, max } => {
            let st = rpc(IpcReq::Status).await?;
            let mut keep_ms = st["clip_keep_ms"].as_u64().unwrap_or(24 * 3600 * 1000);
            let mut keep_count = st["clip_keep_count"].as_u64().unwrap_or(0) as u32;
            if let Some(d) = &duration { keep_ms = parse_duration_ms(d)?; }
            if let Some(m) = &max {
                keep_count = if m == "none" { 0 } else { m.parse().map_err(|_| "--max expects a number or none".to_string())? };
            }
            if duration.is_some() || max.is_some() {
                rpc(IpcReq::ClipKeep { keep_ms, keep_count }).await?;
            }
            if json { return Ok(out(&serde_json::json!({ "clip_keep_ms": keep_ms, "clip_keep_count": keep_count }))); }
            let most = if keep_count == 0 { "no limit".to_string() } else { format!("at most {keep_count}") };
            println!("clips are kept for {}, {most} (pinned clips are kept)", fmt_duration_ms(keep_ms));
        }
        Cmd::Quit => { let _ = rpc(IpcReq::Shutdown).await?; println!("hushd stopped"); }
        Cmd::Wifi(w) => match w {
            WifiCmd::List => {
                let r = rpc(IpcReq::VaultList).await?;
                let nets: Vec<&Value> = r.as_array().unwrap().iter().filter(|e| e["wifi"].as_bool() == Some(true)).collect();
                if json { return Ok(out(&Value::Array(nets.into_iter().cloned().collect()))); }
                if nets.is_empty() { println!("no Wi-Fi networks in the vault (add one: hush wifi add NAME, or hush wifi import)"); }
                for e in nets { println!("{}  {}", &s(e, "id")[..8], s(e, "title")); }
            }
            WifiCmd::Add { ssid, security, hidden, title } => {
                let open = matches!(security.to_ascii_lowercase().as_str(), "none" | "open" | "nopass");
                let password = if open { String::new() } else { rpassword::prompt_password("Wi-Fi password: ").map_err(|e| e.to_string())? };
                let wifi = Some(hush_client::WifiDto { ssid, security, hidden });
                let r = rpc(IpcReq::VaultAdd { entry: EntryDto { title, url: String::new(), username: String::new(), password, notes: String::new(), otp: String::new(), wifi, fields: None } }).await?;
                println!("added {}", &s(&r, "id")[..8]);
            }
            WifiCmd::Qr { query } => {
                let r = rpc(IpcReq::VaultWifi { query }).await?;
                if json { return Ok(out(&r)); }
                let n = r["qr_size"].as_u64().unwrap_or(0) as usize;
                let bits: Vec<bool> = s(&r, "qr_modules").bytes().map(|b| b == b'1').collect();
                print!("{}", terminal_qr(n, &bits));
                println!("{}  ({})", s(&r, "ssid"), match s(&r, "security").as_str() { "none" => "open", "wep" => "WEP", _ => "WPA" });
            }
            WifiCmd::Join { query } => {
                let r = rpc(IpcReq::VaultWifi { query }).await?;
                let w = hush_client::WifiDto { ssid: s(&r, "ssid"), security: s(&r, "security"), hidden: r["hidden"].as_bool().unwrap_or(false) };
                hush_client::wifi::join(&w, &s(&r, "password"))?;
                println!("joining {}", w.ssid);
            }
            WifiCmd::Import { ssid } => {
                let saved = hush_client::wifi::saved(ssid.as_deref())?;
                let have: Vec<String> = rpc(IpcReq::VaultList).await?.as_array().unwrap().iter().filter(|e| e["wifi"].as_bool() == Some(true)).map(|e| s(e, "title")).collect();
                let (mut added, mut skipped) = (0, Vec::new());
                for n in saved {
                    if have.contains(&n.wifi.ssid) { skipped.push(format!("{} (already in the vault)", n.wifi.ssid)); continue; }
                    let ssid = n.wifi.ssid.clone();
                    let entry = EntryDto { title: String::new(), url: String::new(), username: String::new(), password: n.password, notes: String::new(), otp: String::new(), wifi: Some(n.wifi), fields: None };
                    match rpc(IpcReq::VaultAdd { entry }).await {
                        Ok(_) => added += 1,
                        Err(e) => skipped.push(format!("{ssid} ({e})")),
                    }
                }
                println!("imported {added} network{}", if added == 1 { "" } else { "s" });
                for k in skipped { println!("  skipped {k}"); }
            }
        },
        Cmd::Vault(v) => match v {
            VaultCmd::List => {
                let r = rpc(IpcReq::VaultList).await?;
                if json { return Ok(out(&r)); }
                if r.as_array().unwrap().is_empty() { println!("the vault is empty"); }
                for e in r.as_array().unwrap() {
                    println!("{}  {:<28} {:<24} {}", &s(e, "id")[..8], s(e, "title"), s(e, "username"), s(e, "url"));
                }
            }
            VaultCmd::Get { query, password, user, field } => {
                let r = rpc(IpcReq::VaultGet { query }).await?;
                if json { return Ok(out(&r)); }
                if let Some(label) = field {
                    let f = r["fields"].as_array().into_iter().flatten().find(|f| s(f, "label").eq_ignore_ascii_case(&label))
                        .ok_or_else(|| format!("'{}' has no field '{label}'", s(&r, "title")))?;
                    println!("{}", raw(f, "value"));
                }
                else if password { println!("{}", raw(&r, "password")); }
                else if r["wifi"].is_object() {
                    println!("{}\n  Wi-Fi:    {}{}\n  password: {}", s(&r, "title"), s(&r["wifi"], "ssid"), if r["wifi"]["hidden"].as_bool() == Some(true) { " (hidden)" } else { "" }, s(&r, "password"));
                }
                else if user { println!("{}", raw(&r, "username")); }
                else {
                    println!("{}\n  url:      {}\n  username: {}\n  password: {}", s(&r, "title"), s(&r, "url"), s(&r, "username"), s(&r, "password"));
                    if !s(&r, "notes").is_empty() { println!("  notes:    {}", s(&r, "notes")); }
                    if !s(&r, "otp").is_empty() { println!("  one-time code: set (hush vault code {})", &s(&r, "id")[..8]); }
                }
                if !password && !user {
                    for f in r["fields"].as_array().into_iter().flatten() {
                        println!("  {}: {}", s(f, "label"), s(f, "value"));
                    }
                }
            }
            VaultCmd::Add { title, url, user, notes, otp, fields, secret_fields } => {
                let password = rpassword::prompt_password("Password (Enter for none): ").map_err(|e| e.to_string())?;
                let otp = if otp { rpassword::prompt_password("One-time code setup (otpauth:// link or secret): ").map_err(|e| e.to_string())? } else { String::new() };
                let mut extra = Vec::new();
                for f in fields {
                    let (label, value) = f.split_once('=').ok_or_else(|| format!("--field '{f}': write it as LABEL=VALUE"))?;
                    extra.push(hush_client::FieldDto { label: label.to_owned(), value: value.to_owned(), secret: false });
                }
                for label in secret_fields {
                    let value = rpassword::prompt_password(format!("{label}: ")).map_err(|e| e.to_string())?;
                    extra.push(hush_client::FieldDto { label, value, secret: true });
                }
                let r = rpc(IpcReq::VaultAdd { entry: EntryDto { title, url, username: user, password, notes, otp, wifi: None, fields: Some(extra) } }).await?;
                println!("added {}", &s(&r, "id")[..8]);
            }
            VaultCmd::Field { query, label, secret, rm } => {
                let e = rpc(IpcReq::VaultGet { query }).await?;
                let mut fields: Vec<hush_client::FieldDto> = e["fields"].as_array().into_iter().flatten()
                    .map(|f| hush_client::FieldDto { label: raw(f, "label"), value: raw(f, "value"), secret: f["secret"].as_bool() == Some(true) })
                    .collect();
                let at = fields.iter().position(|f| f.label.eq_ignore_ascii_case(label.trim()));
                if rm {
                    let i = at.ok_or_else(|| format!("'{}' has no field '{label}'", s(&e, "title")))?;
                    fields.remove(i);
                } else {
                    let value = if secret { rpassword::prompt_password(format!("{label}: ")).map_err(|e| e.to_string())? } else {
                        eprint!("{label}: ");
                        let mut line = String::new();
                        std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
                        line.trim_end_matches(['\n', '\r']).to_owned()
                    };
                    let f = hush_client::FieldDto { label: label.clone(), value, secret };
                    match at { Some(i) => fields[i] = f, None => fields.push(f) }
                }
                let wifi = e["wifi"].is_object().then(|| hush_client::WifiDto { ssid: raw(&e["wifi"], "ssid"), security: raw(&e["wifi"], "security"), hidden: e["wifi"]["hidden"].as_bool() == Some(true) });
                let entry = EntryDto { title: raw(&e, "title"), url: raw(&e, "url"), username: raw(&e, "username"), password: raw(&e, "password"), notes: raw(&e, "notes"), otp: raw(&e, "otp"), wifi, fields: Some(fields) };
                rpc(IpcReq::VaultUpdate { query: s(&e, "id"), entry }).await?;
                println!("{}", if rm { "field removed" } else { "field set" });
            }
            VaultCmd::Code { query } => {
                let r = rpc(IpcReq::VaultCode { query }).await?;
                if json { return Ok(out(&r)); }
                println!("{}  ({}s left)", s(&r, "code"), r["remaining"]);
            }
            VaultCmd::Otp { query, clear } => {
                let e = rpc(IpcReq::VaultGet { query }).await?;
                let otp = if clear { String::new() } else {
                    rpassword::prompt_password("One-time code setup (otpauth:// link or secret): ").map_err(|e| e.to_string())?
                };
                let entry = EntryDto { title: s(&e, "title"), url: s(&e, "url"), username: s(&e, "username"), password: s(&e, "password"), notes: s(&e, "notes"), otp, wifi: None, fields: None };
                rpc(IpcReq::VaultUpdate { query: s(&e, "id"), entry }).await?;
                println!("{}", if clear { "one-time code removed" } else { "one-time code set" });
            }
            VaultCmd::Rm { query } => { rpc(IpcReq::VaultRm { query }).await?; println!("removed"); }
            VaultCmd::Import { file } => {
                let data = tokio::fs::read(&file).await.map_err(|e| format!("{}: {e}", file.display()))?;
                let r = rpc(IpcReq::VaultImportCsv { data: B64.encode(data) }).await?;
                println!("imported {} entries.\nThe CSV holds your passwords in plain text; delete it now: rm '{}'", r["imported"], file.display());
            }
            VaultCmd::Export { file } => {
                let p = passphrase("Passphrase for the export (at least 8 characters): ", true)?;
                // The engine refuses shorter ones too; saying so here saves the round trip.
                if p.chars().count() < 8 { return Err("the passphrase must be at least 8 characters".into()); }
                let r = rpc(IpcReq::VaultExport { passphrase: p }).await?;
                tokio::fs::write(&file, B64.decode(s(&r, "data")).map_err(|e| e.to_string())?).await.map_err(|e| e.to_string())?;
                println!("wrote {}", file.display());
            }
            VaultCmd::ImportEncrypted { file } => {
                let data = tokio::fs::read(&file).await.map_err(|e| format!("{}: {e}", file.display()))?;
                let p = passphrase("Passphrase: ", false)?;
                let r = rpc(IpcReq::VaultImportEncrypted { data: B64.encode(data), passphrase: p }).await?;
                println!("imported {} entries", r["imported"]);
            }
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_the_network_cannot_drive_the_terminal() {
        let v = serde_json::json!({"name": "iPad\u{1b}]0;owned\u{7}\u{9b}2J", "password": "p\u{1b}w"});
        assert_eq!(s(&v, "name"), "iPad\u{FFFD}]0;owned\u{FFFD}\u{FFFD}2J");
        assert_eq!(raw(&v, "password"), "p\u{1b}w", "piped values stay exact");
        assert_eq!(shown("Zoë's Mac\tok"), "Zoë's Mac\tok");
    }
}

/// "10m", "1h", "90s", "24h" in milliseconds.
fn parse_duration_ms(s: &str) -> Result<u64, String> {
    let (num, unit) = s.trim().split_at(s.trim().find(|c: char| !c.is_ascii_digit()).unwrap_or(s.trim().len()));
    let n: u64 = num.parse().map_err(|_| "expected a duration such as 10m, 1h or 24h".to_string())?;
    let mult = match unit { "s" => 1_000, "m" | "" => 60_000, "h" => 3_600_000, _ => return Err("expected a duration such as 10m, 1h or 24h".into()) };
    Ok(n * mult)
}

fn fmt_duration_ms(ms: u64) -> String {
    match ms {
        m if m % 3_600_000 == 0 => format!("{} h", m / 3_600_000),
        m if m % 60_000 == 0 => format!("{} min", m / 60_000),
        m => format!("{} s", m / 1000),
    }
}
