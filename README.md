# Hush

**Copy here. Paste there. Tell no one.**

A clipboard manager and a password manager for your own devices. No server, no account, no cloud.
Docs: <https://hush.emdzej.pl>. Design: [BRIEF.md](BRIEF.md).

## Status: first version (headless engine + CLI)

Working today, covered by tests and verified with real processes:

- **Identity and recovery:** create an identity (24-word recovery phrase), join more devices.
- **Join with approval:** a new device asks to join; you compare a 6-digit code on both screens and approve.
- **Discovery:** mDNS on the LAN, or `hush peer add host:port` (e.g. over a tailnet).
- **Mutually authenticated QUIC** between devices, pinned to device keys. Unknown devices can only ask to join.
- **Clips:** copies are announced to your devices immediately; content moves only when you paste, verified against its hash. 24 h retention, pinning, 60 s secrets, pause.
- **Passwords:** an encrypted vault synced across devices; import an Apple Passwords CSV; passphrase-encrypted export.
- Keys live in the macOS Keychain or, on Linux, the Secret Service (GNOME Keyring, KWallet, KeePassXC); elsewhere, or when no Secret Service is running, an owner-only file store.

Not done yet (see [BRIEF.md](BRIEF.md) for the plan): global hotkeys and the paste popups, native apps
(macOS, Windows, Linux, iOS, Android), removing a device (key rotation), images and files, honouring
"concealed" clipboard flags, typing passwords into fields, Windows/Linux native key stores and local
control, peer-address gossip.

## Try it

```sh
cargo build --release          # produces target/release/hushd and target/release/hush

# On the first device
hushd &                        # or: hushd --keystore file   (skip the macOS Keychain)
hush init                      # write down the 24 words

# On a second device on the same network
hushd &
hush discover                  # find the first device
hush join laptop               # prints a code
# back on the first device:
hush pending                   # shows the same code
hush approve "123 456"

# Then
hush send "hello"              # on one device
hush clips                     # on the other
hush paste --remote            # fetches it on demand
hush vault import passwords.csv
hush vault get github -p
```

`hush --help` lists everything. `hush pause` stops recording local copies while you handle anything sensitive.

## Layout

| Crate | What |
|---|---|
| `hush-core` | Crypto, identity, device certificates, hybrid clock, signed last-writer-wins log |
| `hush-keystore` | OS key store trait: macOS Keychain, Linux Secret Service, memory, owner-only file fallback |
| `hush-store` | SQLCipher database: op log, clip history, certificates |
| `hush-net` | QUIC transport authenticated by device keys |
| `hush-vault` | Entry encryption, Apple Passwords CSV import, encrypted export |
| `hush-daemon` | The engine (`hushd`): join, discovery, sync, local control socket |
| `hush-cli` | The `hush` command |

## Security notes

- Every trusted device holds the identity signing key and the vault key (both in the OS key store),
  so any device can approve a new one. A compromised device compromises the identity.
- Removing a device is not implemented yet. Until then, treat a lost device as a lost identity: create a new one.
- Clip announcements are authenticated by the connection, not individually signed, and are not relayed.
- TLS uses `ring`, which has no post-quantum key exchange (see BRIEF.md).

## Develop

```sh
cargo test                                          # everything
cargo test -p hush-daemon -- --ignored mdns         # needs working multicast
cargo test -p hush-keystore -- --ignored            # touches the real Keychain (macOS) or Secret Service (Linux)
cd site && pnpm install && pnpm dev                 # the docs site
```
