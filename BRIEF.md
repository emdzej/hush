# Hush: clipboard and password manager

**Tagline:** Copy here. Paste there. Tell no one.

## What it is
A decentralised clipboard manager and password manager with equal standing, for your own devices. No server, no account, no cloud. Devices belong to an **identity**, find each other over LAN or tailnet, and sync end-to-end encrypted.

## Goals
- Seamless clipboard handoff across devices: global hotkeys paste the latest item, or open a picker of recent copies, from any node.
- A long-term password vault replicated across devices, with a credentials picker on a hotkey.
- Both work through one engine: shared identity, transport, key hierarchy, unlock flow.
- Zero infrastructure. Peers discover each other automatically (LAN mDNS, tailnet, manual address).
- Platforms: macOS, Windows, Linux, iOS/iPadOS, Android.
- Import from Apple Passwords (CSV) first. Encrypted export from day one.

## Non-goals (v1)
- Public-internet relay or NAT traversal beyond what a tailnet/VPN provides.
- Multi-user / team sharing. Several identities may coexist on one network, but they never see each other's data.
- Passkeys and attachments in the vault (login entries, with optional one-time codes).

## Identity and trust
- An **identity** is a root keypair derived from the recovery phrase. It signs the first device's certificate and the charter (the public backup key), then is dropped: no device stores it. Each device has its own device key and a certificate signed by the device that approved it; membership is computed from all certificates and removals (`hush_core::membership`).
- The identity has a human name, signed by it and renameable from any trusted device; joining devices list identities by that name. Each device is named after its OS computer name and re-certifies itself when that changes.
- Joining: the new device requests to join; any already-trusted device approves after both sides confirm a short code. The bootstrap device need not be online afterwards.
- Approving, removing devices, exporting, and revealing the recovery key always require re-authentication. On macOS hushd enforces this itself (`Config::lock_after`, `presence.rs`): sensitive IPC requests (`IpcReq::needs_unlock`) fail with `locked:` until an `Unlock` that hushd confirms with LocalAuthentication; 5 minutes idle locks again. On Windows hushd asks with Windows Hello, on Linux through polkit (`pl.emdzej.hush.unlock`); the phones ask for Face ID, the passcode or the screen lock before reveal, copy, export, approve and remove.
- Removing a device starts a new vault key sealed to each remaining device's encryption key. A removed device's later records are refused; it erases its vault and clips when it learns of its removal. Two devices that removed each other are both out until a removal signed with the recovery phrase settles it.
- **Recovery:** a 24-word recovery key shown once at identity creation. A device restored from it presents its certificate and the other devices seal it the vault keys. Daily backups are sealed to the phrase-derived backup key. No server-side recovery.

## Data domains
| | Vault | Clipboard history |
|---|---|---|
| Retention | Forever (tombstones for deletes) | 24 h default, configurable; pinned items kept |
| Sync | Signed append-only op log, hybrid-logical-clock last-writer-wins per entry | Immutable items; announce eagerly, fetch content lazily |
| Content | Login entries (title, URL, username, password, notes) | Text, images, files (size cap, default 100 MB) |
| Sensitivity | Highest | Medium; respects "concealed" flags and per-app deny list |

### Clip sync (two phase)
1. **Announce** (eager): a signed record to all trusted peers: id, type, size, MIME, timestamp, source device, content hash, TTL, optional snippet/thumbnail (off for concealed items, off per device if configured).
2. **Fetch** (lazy): content moves only on paste or pick, pulled from the origin or any peer that cached it, verified by hash. Receiving device caches until TTL.
- Origin offline and not cached: item shown dimmed, not pasteable.
- Pasted vault secrets never enter clipboard history.

## Security
- Keys live in the OS secure store (Keychain/Secure Enclave, DPAPI/Windows Hello, Secret Service, Android Keystore), non-exportable where hardware allows.
- Key hierarchy: random vault key -> wrapped per device by a key held in the OS store; local unlock via biometrics or passphrase.
- Data at rest: SQLite with SQLCipher; the database key is released by the OS store.
- Unlock: per-use, idle timeout (default 5 min desktop, per-use mobile), or until further notice (opt-in, per device, warned). Restart or reboot locks again.
- All records are signed by the writing device; unpaired or removed devices cannot inject history.
- Password paste types into the field (accessibility/input injection) rather than using the clipboard where possible; fallback is clipboard with short TTL.
- Popup windows are excluded from screen capture; passwords masked by default.
- Nothing leaves your devices; no telemetry.
- Honest limits: a stolen unlocked device or a compromised OS defeats the model.

## Network
- One QUIC connection per peer pair (mutual TLS, Ed25519 device certificates chained to the identity). Multiplexed streams for announces, sync and content.
- Discovery layers: mDNS on LAN; Tailscale local API for tailnet peers; peer address gossip; manual `host:port`.

## UX
- Global hotkeys: paste latest clip; clips picker; paste password (credentials picker); lock.
- Popups appear at the caret (accessibility APIs) with fallback to focused element, pointer, then window centre. Non-activating, so the target keeps focus.
- Tray/menu bar with recent clips, devices, lock state. Settings: Devices, Clips, Passwords, Shortcuts, Security.
- Mobile: keyboard extension (clips) and AutoFill provider (passwords). No global hotkeys.
- Wayland is a degraded tier (portal shortcuts, limited placement and clipboard capture).

## Stack
- Core, daemon, CLI: Rust (tokio, quinn + rustls, RustCrypto, rusqlite + SQLCipher, UniFFI for mobile).
- No web technology. Native UIs: SwiftUI/AppKit (macOS, iOS, iPadOS), Kotlin/Compose (Android), Slint (Windows), GTK4 (Linux).
- Core exposes a UI-agnostic state and command API; UIs are thin.

## Milestones
1. Core: crypto, identity and device certs, key hierarchy, storage, signed op log with sync simulation tests. **Done.**
2. Transport and discovery: QUIC mutual auth, mDNS, join/approval flow, CLI `peers|join|approve`. **Done.**
3. Clips: capture, announce/fetch, retention, CLI `send|paste|clips|secret`. **Done (text only).**
4. Vault: entries, sync, Apple Passwords import, encrypted export. **Done** (logins, one-time codes, Wi-Fi networks). The recovery phrase restores the identity on a fresh device, which then rejoins; daily backups sealed to the phrase.
5. Popup spike: non-activating panel with caret placement. **Done on macOS (verified with TextEdit), Linux (X11, in CI) and Windows (in CI).**
6. Desktop UIs: macOS **done** (`apps/macos`); Linux (`apps/linux`, GTK4) **done and verified in CI on X11**, Wayland parts compile-only; Windows (`apps/windows`, Slint) **done and verified on a Windows runner in CI** (56 checks).
7. iOS/iPadOS: app, keyboard and AutoFill extensions **built; app verified in the Simulator** (join, sync, lazy fetch); keyboard extension verified inside Safari (Simulator); AutoFill extension built but never run (needs a real device); no device run. Android (`apps/android`, Compose) **done and verified on an emulator in CI**.

### Known gaps
- Native key stores exist for macOS, iOS, Android (Keystore) and Linux (Secret Service, tested against KDE's only; falls back to an owner-only file); Windows uses the owner-only file store.
- The Linux app is verified in CI on X11 only (Xvfb + openbox). The Wayland portal input and shortcuts, caret placement on Wayland, and GNOME are compile-only; see apps/linux/README.md.
- hushd places the passwords the apps copy, marked so clipboard managers skip them, and honours those markers from other apps. Concealed copies that carry no marker are still recorded; use `hush pause`. Copied files are read on macOS only.
- A removed device that never comes online again keeps what it had synced; one that does wipes its keys, entries and clips. Removal refuses its later records and rotates the vault key; it does not rotate the identity (the recovery phrase stays valid).
- A stolen device that reaches a device which has not heard of its removal can remove its remover too (both end up out): a denial of service, never access, settled with the recovery phrase.
- Peers are found by mDNS or `hush peer add`; addresses are not gossiped between devices.
- Clip announcements are signed by the device they came from and are not relayed.
- The global shortcuts are fixed; content moves through memory (100 MB cap), not streamed to disk.
- The unlock prompts (Touch ID, Face ID, Windows Hello, polkit) have been tried in CI and the Simulator only, not on real devices. On Linux the lock needs the polkit policy (`install.sh --lock`); without it hushd warns and runs unlocked.

## Next
- **Security review follow-ups** (`SECURITY-REVIEW.md`, "Left open"): the Android release key in the repository secrets, the iOS export-compliance answer, and the device checks.
- **Try on devices:** the iOS Share extension, the Credential Exchange import (iOS/macOS 26), and the macOS AutoFill provider and Share extension. All are built, signed and installed; none has been exercised by hand yet.
- **More languages** (every app is in English and Polish; translations in `apps/l10n`, `apps/windows/i18n` and the Android `values-pl`).

## Later
- **Clip history setting (next version).** Today clips are kept for a fixed 24 hours (`clip_ttl_ms`), pinned ones until unpinned, with no limit on how many. Let people choose how long (and possibly how many recent clips) Hush keeps, in every app's Settings and with `hush`; decide whether it is per device or synced across the identity.
- **Sharing between identities** on the same network (e.g. send a clip or a login to another person's identity). Details TBD: it needs an explicit, per-item, consented hand-off that never weakens the rule that identities do not see each other's data.

## Open
- Windows UI: Slint (chosen) vs WinUI 3, revisit after the popup spike.
- Names: `hush`/`hushd` on GitHub, crates.io, Homebrew; domain.
- Mockup feedback (popup density, Enter behaviour in picker, groups/tags, main window for editing) still to be settled.
- TLS crypto provider: `ring` (pure Rust, easy on mobile) has no post-quantum key exchange; `aws-lc-rs` does but needs a C toolchain on every platform. Vault data is long-lived, so decide before 1.0.
