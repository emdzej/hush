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
- Keys live in the macOS Keychain or, on Linux, the Secret Service (tested against KDE's wallet only; GNOME Keyring and KeePassXC are untested); elsewhere, or when no Secret Service is running, an owner-only file store.

Also in this repository:

- **macOS app** (`apps/macos`): menu-bar app with global hotkeys, pickers at the text caret, pasting clips and *typing* passwords (never via the clipboard). See the screenshots at <https://hush.emdzej.pl/guide/apps>.
- **Device removal** with vault-key rotation, **recovery** from the 24-word phrase plus an encrypted backup, **images and files** (chunked, up to 100 MB), macOS "concealed clipboard" filtering.
- **Linux app** (`apps/linux`, GTK4): tray, global shortcuts, pickers, typing passwords. Verified in GitHub Actions on X11 (Xvfb + openbox): shortcut, typing, Tab, paste and placement checks all pass. Wayland portal input and shortcuts, Wayland caret placement and GNOME are compile-only; see `apps/linux/README.md`.
- **iOS app** (`apps/ios`, `crates/hush-ffi`): builds and runs in the iOS Simulator, joined a real Mac with matching codes, synced passwords and fetched clips. The keyboard extension is verified inside Safari in the Simulator (chips insert text; no Full Access, ~28 MB, no network). The AutoFill extension is built but has never run: the Simulator never offers it as a provider, so it needs a real device. No real-device or iPad run yet.

- **Windows app** (`apps/windows`, Slint): tray, hotkeys, caret-anchored non-activating picker, typing passwords, clipboard history exclusion. Verified on a real Windows runner in GitHub Actions (56 checks pass); other target apps, DPI other than 100%, multi-monitor, IMEs and tray clicks are not verified; see `apps/windows/README.md`.

Not done yet (see [BRIEF.md](BRIEF.md)): the Android app, a native Windows key store, a settings UI and configurable hotkeys, concealed-flag detection outside macOS, peer-address gossip, and the post-quantum decision.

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
- Removing a device (`hush remove`) revokes it and rotates the vault key, but a removed device keeps what it had already synced and still knows the identity signing key. It cannot rejoin without an approval, yet if a device is lost, also change the passwords that mattered.
- Clip announcements are authenticated by the connection, not individually signed, and are not relayed.
- TLS uses `ring`, which has no post-quantum key exchange (see BRIEF.md).

## Develop

```sh
cargo test                                          # everything
cargo test -p hush-daemon -- --ignored mdns         # needs working multicast
cargo test -p hush-keystore -- --ignored            # touches the real Keychain (macOS) or Secret Service (Linux)
cd site && pnpm install && pnpm dev                 # the docs site
```

## License

Hush is free software: you can redistribute it and modify it under the terms of the GNU General Public License as
published by the Free Software Foundation, version 3 or (at your option) any later version. See [LICENSE](LICENSE).
