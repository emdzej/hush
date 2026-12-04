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
- TOTP, passkeys, attachments in the vault (login entries only; TOTP is the first follow-up, see Later).

## Identity and trust
- An **identity** is a root keypair created on the first (bootstrap) device. Each device has its own device key and a certificate signed by the identity.
- The identity has a human name, signed by it and renameable from any trusted device; joining devices list identities by that name. Each device is named after its OS computer name and re-certifies itself when that changes.
- Joining: the new device requests to join; any already-trusted device approves after both sides confirm a short code. The bootstrap device need not be online afterwards.
- Approving, removing devices, exporting, and revealing the recovery key always require re-authentication.
- Removing a device rotates the vault key and re-wraps it for the remaining devices. A removed device keeps what it already synced.
- **Recovery:** a 24-word recovery key shown once at identity creation, plus an encrypted export. No server-side recovery.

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
4. Vault: entries, sync, Apple Passwords import, encrypted export. **Done (login entries). Recovery-phrase restore on a fresh device is not wired yet.**
5. Popup spike: non-activating panel with caret placement. **Done on macOS (verified with TextEdit), Linux (X11, in CI) and Windows (in CI).**
6. Desktop UIs: macOS **done** (`apps/macos`); Linux (`apps/linux`, GTK4) **done and verified in CI on X11**, Wayland parts compile-only; Windows (`apps/windows`, Slint) **done and verified on a Windows runner in CI** (56 checks).
7. iOS/iPadOS: app, keyboard and AutoFill extensions **built; app verified in the Simulator** (join, sync, lazy fetch); keyboard extension verified inside Safari (Simulator); AutoFill extension built but never run (needs a real device); no device run. Android not started.

### Known gaps
- No Android app yet. Native key stores exist for macOS, iOS and Linux (Secret Service, tested against KDE's only; falls back to an owner-only file); Windows uses the owner-only file store.
- The Linux app is verified in CI on X11 only (Xvfb + openbox). The Wayland portal input and shortcuts, caret placement on Wayland, and GNOME are compile-only; see apps/linux/README.md.
- "Concealed" clipboard flags are honoured on macOS only; elsewhere use `hush pause`. Copied files are read on macOS only.
- A removed device keeps what it had synced and the identity signing key (every trusted device holds it so any can approve a join). Removal revokes it and rotates the vault key; it does not rotate the identity.
- Peers are found by mDNS or `hush peer add`; addresses are not gossiped between devices.
- Clip announcements rely on the authenticated connection and are not individually signed or relayed.
- No settings UI or configurable hotkeys; content moves through memory (100 MB cap), not streamed to disk.

## Next
- **iOS Share extension:** share text, links, images and files from any app to your other devices (iOS cannot watch the clipboard in the background, so this is the natural "send").
- **Import by Credential Exchange (iOS/macOS 26):** Hush is offered under Apple Passwords' "Export Data to Another App" and imports logins (and one-time-code secrets) without a CSV file on disk.
- **macOS extensions:** an Xcode-built app bundle with an AutoFill credential provider (Safari and app password fields, and the Passwords export) and a Share extension.

## Later
- **One-time codes (TOTP, RFC 6238)** bound to a login. You store the setup secret on the vault entry by scanning the QR code, pasting the `otpauth://` URI or importing it. The code generator is then tied to that entry's website, so it syncs with the login and is offered next to it: the credentials picker and the AutoFill provider fill the code for the same site, and the macOS picker can paste it after the password. The secret is a vault field (signed op log, encrypted like the password). Codes are computed on the device and never go through clip history. Import `otpauth` fields from Apple Passwords where present. First follow-up after v1.
- **Sharing between identities** on the same network (e.g. send a clip or a login to another person's identity). Details TBD: it needs an explicit, per-item, consented hand-off that never weakens the rule that identities do not see each other's data.

## Open
- Windows UI: Slint (chosen) vs WinUI 3, revisit after the popup spike.
- Names: `hush`/`hushd` on GitHub, crates.io, Homebrew; domain.
- Mockup feedback (popup density, Enter behaviour in picker, groups/tags, main window for editing) still to be settled.
- TLS crypto provider: `ring` (pure Rust, easy on mobile) has no post-quantum key exchange; `aws-lc-rs` does but needs a C toolchain on every platform. Vault data is long-lived, so decide before 1.0.
