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
    Init,
    /// List the devices in this identity.
    Devices,
    /// List devices in this identity and whether they are connected.
    Peers,
    /// List Hush devices seen on the local network.
    Discover,
    /// Dial a device by address when discovery is unavailable (e.g. over a tailnet).
    #[command(subcommand)]
    Peer(PeerCmd),
    /// Ask a device to let this one join its identity (address, or a name from `hush discover`).
    Join { target: String },
    /// Devices waiting for you to approve.
    Pending,
    /// Approve a pending device after checking the code matches on both screens.
    Approve { code: String },
    /// Refuse a pending device.
    Deny { code: String },
    /// Send text to your other devices (argument, or stdin if omitted).
    Send { text: Option<String> },
    /// Send a secret: no preview, expires in 60 seconds.
    Secret { text: Option<String> },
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
        /// Also put it on this device's clipboard.
        #[arg(long)]
        copy: bool,
    },
    /// Keep a clip beyond the retention period.
    Pin { id: String },
    Unpin { id: String },
    /// Stop recording local copies (for sensitive work).
    Pause,
    Resume,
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
    },
    /// Add an entry. The password is prompted for, never taken from arguments.
    Add {
        title: String,
        #[arg(long, default_value = "")]
        url: String,
        #[arg(long, default_value = "")]
        user: String,
        #[arg(long, default_value = "")]
        notes: String,
    },
    Rm { query: String },
    /// Import an Apple Passwords (or compatible) CSV export. Delete the file afterwards.
    Import { file: PathBuf },
    /// Write an encrypted export (prompts for a passphrase).
    Export { file: PathBuf },
    /// Read an encrypted export made by `hush vault export`.
    ImportEncrypted { file: PathBuf },
}

fn passphrase(prompt: &str, confirm: bool) -> Result<String, String> {
    if let Ok(p) = std::env::var("HUSH_PASSPHRASE") {
        return Ok(p);
    }
    let p = rpassword::prompt_password(prompt).map_err(|e| e.to_string())?;
    if confirm && rpassword::prompt_password("Repeat: ").map_err(|e| e.to_string())? != p {
        return Err("the two entries differ".into());
    }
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

fn ago(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let s = now.saturating_sub(ms) / 1000;
    match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        _ => format!("{}h ago", s / 3600),
    }
}

fn s(v: &Value, k: &str) -> String {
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
        async move { call(&sock, &req).await.map_err(|e| e.to_string()) }
    };
    let json = cli.json;
    let out = |v: &Value| println!("{}", serde_json::to_string_pretty(v).unwrap());

    match cli.cmd {
        Cmd::Status => {
            let v = rpc(IpcReq::Status).await?;
            if json { return Ok(out(&v)); }
            println!("{} ({})", s(&v, "device_name"), &s(&v, "device_key")[..16]);
            match v["net_id"].as_str() {
                Some(n) => println!("network {n}: {} devices, {} connected", v["devices"], v["connected"]),
                None => match v["joining_code"].as_str() {
                    Some(c) => println!("joining: waiting for approval, code {c}"),
                    None => println!("no identity yet: run `hush init` or `hush join <device>`"),
                },
            }
            println!("listening on {}", s(&v, "listen"));
            if v["pending_joins"].as_u64().unwrap_or(0) > 0 {
                println!("{} device(s) waiting for approval: `hush pending`", v["pending_joins"]);
            }
        }
        Cmd::Init => {
            let v = rpc(IpcReq::Init).await?;
            if json { return Ok(out(&v)); }
            println!("Identity created. Write down this recovery phrase and keep it safe.\nIt is shown only once, and nobody can recover your data without it.\n");
            let words: Vec<_> = s(&v, "phrase").split_whitespace().map(str::to_owned).collect();
            for (i, w) in words.chunks(4).enumerate() {
                println!("  {}", w.iter().enumerate().map(|(j, w)| format!("{:>2}. {:<10}", i * 4 + j + 1, w)).collect::<String>());
            }
        }
        Cmd::Devices => {
            let v = rpc(IpcReq::Devices).await?;
            if json { return Ok(out(&v)); }
            for d in v.as_array().unwrap() {
                println!("{:<20} {}{}", s(d, "name"), &s(d, "key")[..16], if d["this"].as_bool() == Some(true) { "  (this device)" } else { "" });
            }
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
                let net = if d["ours"].as_bool() == Some(true) { "your network".to_owned() } else if s(d, "net").is_empty() { "no identity yet".into() } else { format!("network {}", s(d, "net")) };
                println!("{:<20} {}  {}", s(d, "name"), &s(d, "key")[..16], net);
            }
        }
        Cmd::Peer(PeerCmd::Add { addr }) => { rpc(IpcReq::PeerAdd { addr }).await?; println!("added; hushd will connect when it is reachable"); }
        Cmd::Join { target } => {
            let v = rpc(IpcReq::Join { target }).await?;
            if json { return Ok(out(&v)); }
            println!("Check that the other device shows this code, then approve it there:\n\n    {}\n\nWaiting for approval (run `hush status` to follow)...", s(&v, "code"));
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
        Cmd::Send { text } => {
            let t = text_arg(text)?;
            let v = rpc(IpcReq::ClipSend { data: B64.encode(t), mime: "text/plain".into(), concealed: false }).await?;
            if json { return Ok(out(&v)); }
            println!("sent {}", &s(&v, "id")[..8]);
        }
        Cmd::Secret { text } => {
            let t = match text { Some(t) => t, None => passphrase("Secret: ", false)? };
            rpc(IpcReq::ClipSend { data: B64.encode(t), mime: "text/plain".into(), concealed: true }).await?;
            println!("sent; it expires in 60 seconds and has no preview");
        }
        Cmd::Clips { n } => {
            let v = rpc(IpcReq::ClipList { limit: n }).await?;
            if json { return Ok(out(&v)); }
            if v.as_array().unwrap().is_empty() { println!("no clips in the last 24 hours"); }
            for c in v.as_array().unwrap() {
                let snippet = c["snippet"].as_str().map(|t| t.replace('\n', " ")).unwrap_or_else(|| format!("({}, {} bytes)", s(c, "mime"), c["size"]));
                let state = if c["cached"].as_bool() == Some(true) { "" } else if c["online"].as_bool() == Some(true) { "  [on demand]" } else { "  [device offline]" };
                println!("{}  {:<8} {:<14} {}{}{}", &s(c, "id")[..8], ago(c["created_ms"].as_u64().unwrap_or(0)), s(c, "origin_name"), snippet.chars().take(60).collect::<String>(), state, if c["pinned"].as_bool() == Some(true) { "  *" } else { "" });
            }
        }
        Cmd::Paste { id, remote, index, copy } => {
            let v = rpc(IpcReq::ClipGet { id, index, remote_only: remote, copy }).await?;
            if json { return Ok(out(&v)); }
            let bytes = B64.decode(s(&v, "data")).map_err(|e| e.to_string())?;
            std::io::stdout().write_all(&bytes).map_err(|e| e.to_string())?;
            if std::io::IsTerminal::is_terminal(&std::io::stdout()) { println!(); }
        }
        Cmd::Pin { id } => { rpc(IpcReq::ClipPin { id, pinned: true }).await?; println!("pinned"); }
        Cmd::Unpin { id } => { rpc(IpcReq::ClipPin { id, pinned: false }).await?; println!("unpinned"); }
        Cmd::Pause => { rpc(IpcReq::Pause { paused: true }).await?; println!("not recording local copies"); }
        Cmd::Resume => { rpc(IpcReq::Pause { paused: false }).await?; println!("recording local copies"); }
        Cmd::Quit => { let _ = rpc(IpcReq::Shutdown).await?; println!("hushd stopped"); }
        Cmd::Vault(v) => match v {
            VaultCmd::List => {
                let r = rpc(IpcReq::VaultList).await?;
                if json { return Ok(out(&r)); }
                if r.as_array().unwrap().is_empty() { println!("the vault is empty"); }
                for e in r.as_array().unwrap() {
                    println!("{}  {:<28} {:<24} {}", &s(e, "id")[..8], s(e, "title"), s(e, "username"), s(e, "url"));
                }
            }
            VaultCmd::Get { query, password, user } => {
                let r = rpc(IpcReq::VaultGet { query }).await?;
                if json { return Ok(out(&r)); }
                if password { println!("{}", s(&r, "password")); }
                else if user { println!("{}", s(&r, "username")); }
                else {
                    println!("{}\n  url:      {}\n  username: {}\n  password: {}", s(&r, "title"), s(&r, "url"), s(&r, "username"), s(&r, "password"));
                    if !s(&r, "notes").is_empty() { println!("  notes:    {}", s(&r, "notes")); }
                }
            }
            VaultCmd::Add { title, url, user, notes } => {
                let password = rpassword::prompt_password("Password: ").map_err(|e| e.to_string())?;
                let r = rpc(IpcReq::VaultAdd { entry: EntryDto { title, url, username: user, password, notes } }).await?;
                println!("added {}", &s(&r, "id")[..8]);
            }
            VaultCmd::Rm { query } => { rpc(IpcReq::VaultRm { query }).await?; println!("removed"); }
            VaultCmd::Import { file } => {
                let data = tokio::fs::read(&file).await.map_err(|e| format!("{}: {e}", file.display()))?;
                let r = rpc(IpcReq::VaultImportCsv { data: B64.encode(data) }).await?;
                println!("imported {} entries.\nThe CSV holds your passwords in plain text; delete it now: rm '{}'", r["imported"], file.display());
            }
            VaultCmd::Export { file } => {
                let p = passphrase("Passphrase for the export: ", true)?;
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
