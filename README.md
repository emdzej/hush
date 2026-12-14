# Hush

**Copy here. Paste there. Tell no one.**

A clipboard manager and a password manager for your own devices. No server, no account, no cloud, no subscription.
Docs: <https://hush.emdzej.pl>. Design: [BRIEF.md](BRIEF.md).

[![Download on the App Store](site/public/badges/app-store-black-en.svg)](https://apps.apple.com/app/id6845405760)

**On the App Store** for iPhone and iPad (a one-time $4.99; the same purchase will cover the Mac version, coming soon), and **coming soon to Google Play** for Android. Everything else, including the `hush` command line for macOS, is a free download from [Releases](https://github.com/emdzej/hush/releases) or a build from source.

## Status: early, on every platform

Native apps for macOS, Windows, Linux, iOS/iPadOS and Android, on one Rust engine (`hushd`, also usable from the `hush` command line). Each app's README says exactly what has been verified and how; the short version:

- **Identity and devices:** an identity with a 24-word recovery phrase; new devices join after you compare a 6-digit code on both screens; removal rotates the vault key; recovery from the phrase plus an encrypted backup.
- **Finding each other:** mDNS on the LAN, a typed address (e.g. over a tailnet), or **Bluetooth LE** between a phone and a computer with no shared network. Every connection is mutually authenticated QUIC pinned to device keys, also over Bluetooth.
- **Clips:** copies are announced at once; content (text, images, files up to 100 MB) moves only when you paste, checked against its hash. 24 h retention, pinning, 60 s secrets, pause.
- **Passwords:** an encrypted, synced vault with one-time codes (TOTP), **keys and other credentials** with labelled fields (an S3 access key ID and secret access key, say), and **Wi-Fi networks** (QR codes to join, join from the app, import the networks a computer knows). Import from Apple Passwords (CSV, or *Export Data to Another App* on iOS 26+ / macOS); passphrase-encrypted export.
- **Filling and saving:** desktop pickers at the caret that *type* passwords (never via the clipboard); AutoFill on iOS and Android; saving typed logins on iOS 26.2+ and Android.
- **Keys** live in the macOS/iOS Keychain, the Linux Secret Service (tested with KDE's wallet only), the Android Keystore or, on Windows, DPAPI; where no Secret Service runs, an owner-only file store.
- **Lock:** after 5 minutes idle the engine asks for you (Touch ID, Windows Hello, or your password through polkit on Linux) before a password is shown, typed, copied or exported and before a device is approved or removed; the phones ask for Face ID or the screen lock at the same points.
- **Install scripts** for release packages (`scripts/install`): per user, no root, with uninstall.

CI covers the engine on Linux, macOS and Windows, and drives the Linux (X11), Windows and Android (emulator) apps end to end. Not verified anywhere: Bluetooth between real radios, real Wi-Fi joins, saving from a real browser, Wayland portals.

Not done yet (see [BRIEF.md](BRIEF.md)): a browser extension (saving passwords on desktops), Bluetooth between two phones or two computers, peer-address gossip, published release builds (the release workflow signs the Android app and attests every file, but needs the release key; the Mac app goes through the Mac App Store, so releases carry only the macOS command line), and the post-quantum decision. The security review and what is left of it are in [SECURITY-REVIEW.md](SECURITY-REVIEW.md).

## Try it

```sh
cargo build --release          # produces target/release/hushd and target/release/hush

# On the first device
hushd &                        # or: hushd --keystore file   (skip the macOS Keychain)
hush init                      # write the 24 words on paper

# On a second device on the same network
hushd &
hush discover                  # find the first device
hush join laptop               # prints a code, then asks you to confirm it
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
| `hush-net` | QUIC transport authenticated by device keys, over UDP or over Bluetooth LE links |
| `hush-vault` | Entry encryption, labelled fields, one-time codes, Wi-Fi networks and their QR codes, Apple Passwords CSV import, encrypted export |
| `hush-daemon` | The engine (`hushd`): join, discovery, sync, the desktop Bluetooth LE central, local control socket |
| `hush-client` | The control-socket protocol and client the desktop apps and the CLI use |
| `hush-ffi` | The engine embedded in the iOS and Android apps (UniFFI) |
| `hush-cli` | The `hush` command |

## Security notes

- No device stores the identity key: it is derived from the recovery phrase when the identity is created or
  restored, and dropped. Devices vouch for the devices they approve, and every device decides membership from
  the same signed records. Each device holds the vault keys, sealed to it, in the OS key store.
- Removing a device (`hush remove`) revokes it and starts a new vault key sealed to the remaining devices only.
  A removed device erases its passwords and clips when it next comes online; one under someone else's control
  will not, so also change the passwords that mattered. Two devices that remove each other are both out until
  the recovery phrase settles it (Remove in any app, then the words; or `hush remove --with-phrase`).
- Daily backups are sealed to a key derived from the recovery phrase: any device writes them, only the phrase
  opens them.
- Clip announcements are signed by the device they came from and are not relayed.
- Release files carry build provenance: `gh attestation verify FILE --repo emdzej/hush` checks which commit and workflow run built them.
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
