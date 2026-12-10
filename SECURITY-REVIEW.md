# Hush security and design review

Reviewed 2026-12-05 at commit `2482dc8`. Scope: the Rust engine (`crates/`), all five apps and their extensions, tests,
build and CI configuration, release and install scripts, and the documentation. Start with the index below; the
passes after it hold the detail, in the order the work was done. "Confirmed" means reproduced with a throwaway test;
everything else is from reading the code. Nothing was run on a real Windows, Linux, iOS or Android device.

## Fix status

Every finding below has been worked on, and the fixes are merged into `main` (pull request #3). The index gives
each one's status and the commit message names the findings it fixes. What is left needs the owner or a real device;
it is listed under "Left open" at the end of this section. Regression tests are in `crates/hush-daemon/tests/e2e.rs`,
`crates/hush-core/src/oplog.rs` and the apps' own suites.

The first fixes:

| Item | What changed | Still open |
| --- | --- | --- |
| C2 | Vault keys are merged and the whole set is written back (`add_vault_keys`). Export refuses an incomplete vault. | Installs that already rotated and restarted have lost the old keys locally; they come back only if another device still holds them and re-grants. `vault_list` still hides entries it cannot open. |
| C3 | Superseded by the H1 work: a removal lists the hashes of the removed device's records it keeps (`Revocation.keep`), and only those stay valid (`Membership::accepts_op`, `LwwMap::apply_if`), in the engine and the extension reader. Removals from before the list existed keep what the device wrote up to their date. Heals existing installs: the ops are still in the log. | An entry the removed device wrote that reached nobody before removal is dropped, by design. |
| C1 | Join is now two steps: the joiner commits to a nonce, the approver answers with its own, the joiner reveals. The code covers both keys and both nonces, so it cannot be searched for. The old request is refused. Two requests with the same code are both turned away. Names from unapproved devices are cleaned and capped at 64 characters. Later: the joining device takes the grant only after the person confirms the code there too (`join_confirm`, `Status.join_granted` / `join_confirmed`, `hush join` asks, `hush confirm`), with the question in all five apps; answering no stops the join at once. | Old and new versions cannot join each other. |

Later, after the owner chose the designs for H1/H3, H5, H6 and M1:

| Item | What changed | Still open |
| --- | --- | --- |
| H1 | No device stores the identity key: it signs the first certificate and the charter, then is dropped; the grant no longer carries it. Certificates, removals and the identity name name their signer; a member signs the certificate of the device it approves. `hush_core::membership` computes members from all records at once (order-independent fixpoint): a removed device's later records are refused unless a removal lists them, so it cannot vouch, remove or backdate. Devices that removed each other are both out (flagged in `Status.removal_conflict`) until a removal signed with the recovery phrase settles it (`remove_device_with_phrase`, `hush remove --with-phrase`). Vault keys are sealed per device (X25519 `enc` key in each certificate, `hush.ks.*` ops); a rotation seals only to remaining members. A removed device erases its vault keys, entries and clips when it learns of the removal. Installs that kept `identity-seed` write the charter from it once and delete it. New certificates, removals and ops are forwarded to connected peers. | The mutual-removal case is a denial of service until settled with the phrase (documented); every app shows it and offers the phrase removal. Old and new versions cannot sync membership. |
| H3 | The phrase derives a backup key (charter). hushd writes a daily backup sealed to it (default `<data dir>/backups`, keep 7, `hush backup-dir`), `hush backup`, `hush restore-backup`; FFI `backup_data` / `restore_backup`. A device restored from the phrase presents its certificate (`Req::Present`) and the others seal it the vault keys. Every app shows the last backup, backs up on request and restores a backup with the words; the phones write a daily backup too (`<app data>/backups`). | |
| H5 | The apps hand secrets to hushd (`ClipboardSecret`), which writes them marked for clipboard managers (KDE password hint, Windows exclude-from-history/monitoring/cloud), clears them, and skips them in its own watcher; the watcher also honours those markers from other apps. | Builds and passes its unit tests on Linux and in Windows CI; not yet tried on a live desktop. |
| M1 | Previews are off by default (`clip_previews`), with a setting in every app and `hush previews on`. A device shows its own text clips' previews locally. | |
| M2 | Epochs are `max(prev + 1, now in seconds)`, and a restored device starts at the current time. When two rotations still pick the same epoch, every device keeps the key whose seal wins in the log and rewrites what it can read with the other one. | |
| L26 | `IpcReq`'s `Debug` prints only the command name. | |
| H2/H6 | hushd has a lock (`Config::lock_after`, 5 min idle; `hushd --no-lock` / `--lock-after`). While locked, `vault_get`, `vault_code`, `vault_wifi`, `vault_export`, `vault_rm`, `approve` and `device_remove` (without the phrase) answer `locked:`. `Unlock` makes hushd itself ask for Touch ID or the login password (LocalAuthentication, `presence.rs`), so a local process cannot unlock without the person. The Swift client and the CLI unlock and retry on their own; the menu has Lock Passwords. Vault keys stay in memory: hushd can read them from the Keychain without user presence anyway, so dropping them would protect nothing until the Keychain items themselves require presence. | On Windows hushd asks with Windows Hello (`UserConsentVerifier`), on Linux through polkit (`pl.emdzej.hush.unlock`, your own password; `install.sh --lock` installs the policy); without either it warns and runs unlocked. iOS asks for Face ID or the passcode before a password is shown or copied and before export, approve and remove (5-minute grace, ended when the app leaves the screen); Android asks for the screen lock at the same points and says when the phone has none. None of these prompts has been tried on a real device. IPC peers are not authenticated by code signature. |

The medium and low findings were fixed after these, one commit per group; see the index.

Left open:

- **H4, owner:** the Android release needs the release key in the repository secrets (`ANDROID_KEYSTORE_B64`,
  `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`); without it no APK is released. The
  macOS app is now Developer ID signed, notarised and stapled on the owner's Mac (`scripts/release-mac.sh`, which
  runs `DEVELOPER_ID=1 apps/macos/build-app.sh`); notarisation in CI would need the certificate and an App Store
  Connect API key in the repository secrets.
- **L36, decided:** `Info.plist` no longer carries `ITSAppUsesNonExemptEncryption`. App Store Connect asks the
  export-compliance questions for each build; the answer is standard encryption algorithms (TLS 1.3, SQLCipher,
  XChaCha20-Poly1305) and not offered in France, which needs an ANSSI declaration first. `true` would need a
  documentation code that exists only when documents were uploaded; `false` would claim an exemption.
- **L23:** X11 lets any client watch keys; Hush cannot change that. The tray part is fixed.
- IPC peers are not authenticated by code signature (the lock covers what matters: unlocking needs the person).
- Not tried on real devices: the Touch ID, Face ID, Windows Hello and polkit prompts, and the iOS keychain-group
  move. The minified Android release runs on the CI emulator (`tests/ci-release.sh`, signed with a throwaway key:
  it starts, and creating an identity reaches the recovery words).

## Index of findings

Every finding in this file, in one place. Details are in the pass named in the last column. "Confirmed" means
reproduced by a test; everything else is from reading the code. Nothing was verified on a real device.

### Critical and high

| # | Finding | Status | Where |
| --- | --- | --- | --- |
| C1 | The join code could be forged; the grant hands over the identity and vault keys | Confirmed; fixed | Critical |
| C2 | Rotating the vault key lost every older key after a restart | Confirmed; fixed | Critical |
| C3 | Removing a device hid every entry that device last wrote | Confirmed; fixed | Critical |
| H1 | Device removal is not cryptographically real (a removed device keeps the identity key) | Fixed | High |
| H2 | No lock in the engine: any local process that reaches the socket gets everything | Fixed on every platform; the prompts were not tried on real devices | High |
| H3 | The recovery phrase restores the identity key and nothing else | Fixed (engine, CLI, every app) | High |
| H4 | Releases cannot be verified; the Android release is a debug build | Fixed (pinned inputs, provenance, signed release build); the Android key needs the owner; the macOS app is notarised | High |
| H5 | On Linux and Windows the daemon records passwords that Hush itself copies | Fixed; builds and tests pass on Linux and Windows, not yet tried on a live desktop | Second pass |
| H6 | No authentication inside the macOS, iOS, Linux and Windows apps; partial on Android | Fixed with the H2 lock and the phone gates | Fifth pass |

### Medium

| # | Finding | Status | Where |
| --- | --- | --- | --- |
| M1 | Clip previews (80 characters) go to every device at once | Fixed | Medium |
| M2 | Two devices rotating at once produce the same epoch with different keys | Fixed | Medium |
| M3 | Every connect sends the whole op log in one 16 MB-capped message | Fixed | Medium |
| M4 | The clock accepts far-future timestamps and can overflow | Fixed | Medium |
| M5 | Unauthenticated peers can exhaust streams and join slots | Fixed | Medium |
| M6 | Android Autofill trusts the web domain reported by any app | Fixed | Medium |
| M7 | Site matching has no public-suffix list and matches parent and child domains both ways | Fixed | Medium, seventh pass |
| M8 | Windows keys are plain files; the control pipe has a default ACL and a predictable name | Fixed (DPAPI keys, owner-only pipe) | Medium |
| M9 | Keychain items are not marked this-device-only | Fixed (iOS; the macOS login keychain does not move) | Medium |
| M10 | Backup key derivation uses weak fixed parameters | Fixed | Medium |
| M11 | Clip announcements are unsigned | Fixed | Medium |
| M12 | The extension reader had C2 and C3 as well (fixed with them) | Fixed | Second pass |
| M13 | The Bluetooth presence token is keyed only by the public identity key | Fixed | Second pass |
| M14 | Approving a join is one click on a requester-named item, with no confirmation | Fixed | Third, seventh pass |
| M15 | Bluetooth exposes the unauthenticated join endpoint within radio range | Fixed | Third pass |
| M16 | Wi-Fi passwords on command lines; Windows exports saved networks in clear | Fixed | Third pass |
| M17 | The Windows picker can type a password into the wrong window | Fixed | Fourth pass |
| M18 | Screen-capture exclusion covers only the recovery phrase; Wi-Fi QR shown without a tap on Windows, macOS, iOS | Fixed | Fourth, seventh pass |
| M19 | The approve button can move under the pointer | Fixed | Fourth pass |
| M20 | Android export, approve and remove bypass its authentication gate | Fixed | Fifth pass |
| M21 | Android Autofill can take the site from the wrong frame | Fixed | Fifth pass |
| M22 | M17 on macOS and Linux as well | Fixed | Fifth, seventh pass |
| M23 | AutoFill offers logins for other sites when nothing matches (always, on Android) | Fixed | Fifth, eighth pass |
| M24 | Windows clients do not check who owns the pipe they talk to (client side of M8) | Fixed | Sixth pass |
| M25 | Desktop pickers trust the window title; a bare digit key types a password | Fixed | Sixth, seventh pass |
| M26 | The shipped Android app does not block screenshots (follows from H4) | Fixed | Sixth pass |
| M27 | The backup passphrase rule is not enforced by the engine; iOS allows an empty one | Fixed | Seventh pass |
| M28 | Build inputs are not pinned (actions, Gradle, dependencies) | Fixed | Ninth pass |
| M29 | The Linux and Windows app workflows do not run on `main` | Fixed | Ninth pass |

### Low

| # | Finding | Status | Where |
| --- | --- | --- | --- |
| L1–L5 | mDNS advertises static identifiers; manual peers redialled every 3 s; `discovered` unbounded; data directory briefly world-readable; iOS keyboard can read the vault keys | Fixed | Low |
| L6 | Bluetooth link queues are unbounded | Fixed | Second pass |
| L7 | Secret clips can live about twice their 60 s; deleted content is not overwritten | Fixed | Second pass |
| L8 | macOS leaves pasted file clips in a temporary folder | Fixed | Second pass |
| L9 | `hush secret TEXT` puts the secret on the command line (same as L24) | Fixed | Second pass |
| L10 | iOS clips may travel through Universal Clipboard | Fixed | Second pass |
| L11 | The apps offer to save the recovery phrase as a plain text file | Fixed (apps and CLI: `hush init --save` is refused) | Second pass |
| L12 | Test hooks ship in release builds (Windows and Linux; macOS and iOS are debug-only) | Fixed | Third, sixth pass |
| L13 | The apps start whatever `hushd` they find on `PATH` | Fixed | Third pass |
| L14 | Bluetooth driver state grows without limit | Fixed | Third pass |
| L15 | The iOS Share extension leaves plain copies of shared files | Fixed | Fourth pass |
| L16 | Windows writes the recovery phrase and backup with default permissions | Fixed | Fourth pass |
| L17 | The iOS Bluetooth peripheral has the same issues as Android (M15, L14) | Fixed with M15 and L14 | Fourth pass |
| L18 | Robustness: blocking IPC on the Linux UI thread; a Windows task that never stops | Fixed | Fourth pass |
| L19 | The docs site's dev dependencies have open advisories | Fixed | Fourth pass |
| L20 | Android and Windows never delete fetched file clips | Fixed | Fifth, eighth pass |
| L21 | The Android restore field lets a keyboard learn the recovery words | Fixed | Fifth pass |
| L22 | macOS main window is capturable except during the recovery phrase | Fixed | Fifth pass |
| L23 | Linux X11 typing is observable by other X clients | Tray fixed; X11 key snooping is inherent | Fifth pass |
| L24 | Same as L9, plus `HUSH_PASSPHRASE` in the environment and no minimum passphrase in the CLI | Fixed | Sixth pass |
| L25 | The CLI prints network-supplied names to the terminal unescaped | Fixed | Sixth pass |
| L26 | `IpcReq` can print the recovery phrase and passphrases through `Debug` | Fixed | Sixth pass |
| L27 | Android decodes image clips of any size; its gate is skipped with no lock screen | Fixed | Sixth pass |
| L28 | Secret clips show their content in the phone keyboards | Fixed | Seventh pass |
| L29 | iOS: phrase can be saved to iCloud Drive; swipe-delete has no confirmation; fetched files left behind | Fixed | Seventh pass |
| L30 | macOS "open website" opens any URL scheme | Fixed | Seventh pass |
| L31 | More secret-holding types derive `Debug` | Fixed | Seventh pass |
| L32 | The Windows self-test is destructive and ships in release builds | Fixed | Eighth pass |
| L33 | The iOS keyboard extension holds the identity seed and vault keys (same as the last item of L1–L5) | Fixed | Ninth pass |
| L34 | No release-profile hardening; unused `tls12` and `ashpd` features | Fixed | Ninth pass |
| L35 | `hush-win --launch-test` ships in release builds | Fixed | Ninth pass |
| L36 | iOS export-compliance declaration to confirm | Declared per build in App Store Connect: standard algorithms, not in France | Ninth pass |

Also recorded: the `curve25519-dalek` advisory RUSTSEC-2026-0620 (assessed, not exploitable as built; third and
fourth pass), three tables of documentation that disagrees with the code, and the test-coverage gaps (seventh and
eighth pass).

## Critical

### C1. The join code can be forged; the grant hands over the identity and vault keys (confirmed)

- The 6-digit code is `SHA256("hush/sas/v1", lo, hi) mod 10^6` over two static public keys (`hush-daemon/src/daemon.rs:68`).
  Both keys are advertised in mDNS.
- An attacker on the LAN generates device keys until one shows the same code on the approver's screen. A probe found a
  collision after 1,977,216 keys in 38 s on a laptop.
- `resolve_join` approves the first pending request with that code (`daemon.rs:546`), so the attacker only has to ask
  first, using the same device name. No man in the middle is needed.
- The grant carries the identity seed and every vault key (`proto.rs:49`).
- The joining side has the mirror problem: it accepts any identity from whoever answered, so it can be absorbed into an
  attacker's network.

Fix: commit-then-reveal fresh nonces before the code is derived (the attacker then gets one 1-in-10^6 guess per
attempt), or a PAKE with the code typed in. Approve a specific device key, never "the request with this code". Limit
attempts.

### C2. Rotating the vault key loses every older key after a restart (confirmed)

- `set_vault_keys` serialises only the keys passed in and overwrites the stored list (`daemon.rs:662`). After a
  rotation only the newest epoch is in the key store.
- Probe: put entry, rotate, restart. The old entry returns "this entry uses a newer key than this device has yet" and
  is missing from `vault_list`.
- Devices that adopt a rotation (`adopt_rotations`) do the same, so once every device has restarted the old keys are
  gone everywhere and pre-rotation passwords are unrecoverable.
- `vault_list` and `vault_all` skip entries they cannot open (`filter_map`), so the vault just looks smaller and an
  export made then is silently incomplete.

Fix: persist the merged map. Never drop undecryptable entries silently: list them as locked and refuse to export an
incomplete vault without saying so. Add a restart-after-rotation test.

### C3. Removing a device hides every entry that device last wrote (confirmed)

- On start the op log is replayed against the current trusted set (`daemon.rs:249`), and `apply_revocation` deletes the
  certificate. Ops signed by a revoked device are then rejected with `UntrustedDevice`.
- Probe: phone writes an entry, laptop removes the phone. Entry readable in the same process, gone after a restart.
- A device that joins later never accepts those ops either, so replicas disagree.

Fix: validate an op against membership at the time it was written (keep revoked certificates, with the revocation
time, and accept ops whose HLC precedes it), or re-sign surviving entries during removal.

## High: design concepts

### H1. Device removal is not cryptographically real

- Every trusted device holds the identity seed, so a removed device can still sign certificates and revocations.
- The new vault key is wrapped under the previous key (`daemon.rs:761`), which the removed device holds. BRIEF.md says
  it is re-wrapped for the remaining devices.
- Exclusion therefore depends only on the removed device never reaching a peer that still trusts it. A device that was
  offline during the removal is such a peer: the removed device can push it a certificate for a fresh key and forged
  revocations of the other devices, and both spread on the next sync.
- A cooperative removed device is not asked to wipe itself.

Fix: keep the identity key off devices (derive it from the phrase only and use it rarely, or replace it with a signed
membership log where devices vouch for devices). Seal each new vault key to each remaining device's public key. Wipe
on receipt of one's own revocation.

### H2. No lock in the engine

- BRIEF.md and `site/guide/security.md` promise unlock per use, an idle timeout, and re-authentication for approve,
  remove, export and revealing the phrase. `hushd` has no locked state; vault keys are in memory for its whole life.
- Any process running as the user can read every password, export the vault, approve a join, remove devices or shut the
  daemon down through the control socket (`ipc.rs`).
- Only the Android app and the iOS/macOS AutoFill extensions ask for the device credential. No gate was found in the
  macOS, iOS, Windows or Linux main apps.

Fix: a lock state in the engine (vault keys released by the OS store behind user presence, dropped on idle), with
sensitive IPC commands refused while locked. Authenticate the IPC peer (code signature / peer credentials).

### H3. The recovery phrase restores the identity key and nothing else

- The vault returns only from a separate passphrase-encrypted export the user must have made by hand.
- A restore while other devices still exist creates a second, disconnected network with the same identity.

Fix: derive a backup key from the phrase, write encrypted backups automatically, and let a restored device rejoin
existing devices.

### H4. Releases cannot be verified; the Android release is a debug build

- `release.yml` ships `app-debug.apk`: debuggable, signed with a throwaway key (no updates possible), and with
  screenshot protection off (`MainActivity.kt:49`, `AutofillAuthActivity.kt:48`).
- macOS builds are ad-hoc signed; `scripts/install/macos.sh` strips quarantine.
- `SHA256SUMS` is unsigned and sits beside the files it describes. No signatures, no provenance attestations.
- Only `actions/checkout` is pinned by commit. `Swatinem/rust-cache` is used in the release job.
- CI runs no `cargo audit`, `cargo deny` or clippy. OpenSSL is vendored through SQLCipher and needs tracking.

## Medium

| # | Finding | Where |
|---|---|---|
| M1 | The first 80 characters of every text clip are sent to all devices at once, contradicting "content moves only when you paste". Outside macOS nothing detects concealed copies, so a password copied from another manager is replicated in full and kept 24 h. | `daemon.rs:857` |
| M2 | Two devices rotating at the same time write the same epoch with different keys. The loser never adopts the winner's key and its entries become unreadable elsewhere. | `daemon.rs:756-786` |
| M3 | Every connect sends the whole op log both ways in one message capped at 16 MB, with no compaction. Past that size sync fails for good. | `daemon.rs:1136,1149`, `hush-net/src/frame.rs:6` |
| M4 | The clock is advanced from ops that failed verification and has no bound on future timestamps; the counter can overflow. One far-future op pins an entry. | `daemon.rs:1204`, `hush-core/src/hlc.rs` |
| M5 | Unauthenticated peers get unlimited streams with 16 MB buffered per message, and can hold all 8 pending-join slots for 10 minutes each, blocking real joins. | `daemon.rs:1222-1319` |
| M6 | Android Autofill trusts `webDomain` from any app without checking it is a known browser, and labels entries "matches". No Digital Asset Links check for native apps. | `HushAutofillService.kt`, `AutofillAuthActivity.kt` |
| M7 | Domain matching has no public-suffix list (`github.io` matches `evil.github.io`). With no match, iOS and macOS show the whole vault. | `apps/ios/Shared/Formatting.swift:55`, `Format.kt:56` |
| M8 | Windows keys are plain files beside the database, so SQLCipher adds nothing there (documented). The control pipe has the default ACL and a predictable name; pipe squatting by another local user looks possible (not tested). | `hush-keystore/src/lib.rs`, `ipc.rs:269` |
| M9 | Keychain items set no this-device-only accessibility class, so the device key can move to another device in an encrypted backup. | `hush-keystore/src/macos.rs` |
| M10 | The export uses Argon2 defaults (19 MiB, 2 passes) with no parameters in the header, so they cannot be raised later; any non-empty passphrase is accepted. | `hush-vault/src/lib.rs` |
| M11 | Clip announcements are unsigned; any trusted device can announce clips as any other. | `daemon.rs:1212` |

## Low

- mDNS advertises a static device key, identity hash, device name and identity name, which makes the rotating
  Bluetooth token pointless for tracking resistance.
- Manual peers are redialled every 3 s even while connected.
- `discovered` grows without limit from mDNS records.
- The data directory is world-readable until the control socket is bound; `--extra-socket` chmods its parent directory.
- The iOS keyboard extension can read the vault keys though it only needs clips (one database key, one access group).

## Documentation that disagrees with the code

| Claim | Where | Reality |
|---|---|---|
| All records are signed by the writing device | BRIEF.md, security.md | Clip announcements are not (README says so) |
| Removed devices cannot inject data | security.md | H1 |
| The rotated key is re-wrapped for the remaining devices | BRIEF.md | Wrapped under the previous key |
| Unlock per use / idle timeout; re-authentication for sensitive actions | BRIEF.md, security.md | H2 |
| Android not started; recovery restore not wired | README, BRIEF.md | Both exist |
| The Bluetooth token keeps you from being recognised | security.md | mDNS identifiers are static |

## What is sound

XChaCha20-Poly1305 with random nonces and bound associated data; domain-separated Ed25519 signatures; TLS 1.3 pinned
to device keys; clip content verified against its announced hash; a convergent last-writer-wins map with a property
test; secrets zeroised in the core types; popups excluded from screen capture on macOS and Windows.

## Suggested order

1. C2 and C3: small, and they lose data today.
2. C1: replace the join exchange.
3. H1 with H3: a redesign of the key hierarchy that changes wire and storage formats, so before anyone relies on them.
4. H5 with M1 (small: stop the daemon recording Hush's own copies, previews off by default).
5. H2, then H4, then the medium list.

## Second pass (extension reader, link layer, desktop apps, iOS, CLI)

All from reading the code; none of these were run.

### H5. On Linux and Windows the daemon records passwords that Hush itself copies

- The Linux app marks a copied password with `x-kde-passwordManagerHint` (`apps/linux/src/main.rs:115`) and the Windows
  app with `ExcludeClipboardContentFromMonitorProcessing` (`apps/windows/app/src/clipboard.rs:174`).
- `hushd`'s watcher on those platforms polls plain text through `arboard` and looks at neither marker
  (`hush-daemon/src/clipboard.rs`, the non-macOS `spawn`). It only skips text that `hushd` wrote itself.
- So a password or one-time code copied from the Hush app becomes an ordinary clip: kept 24 h, announced to every
  device, with the first 80 characters (the whole password) in the preview (M1).
- The Linux app tells the user copied passwords "are never sent to your other devices".
- The same path re-records every clip the app pastes, so pasting a clip creates a duplicate announcement.

Fix: the apps should hand secrets to `hushd` to place on the clipboard (so its own-write guard applies) or bracket the
copy with a pause; the watcher should read the platform markers; previews should be off by default.

### More medium and low findings

| # | Finding | Where |
|---|---|---|
| M12 | The extension reader has C2 and C3 too: it loads only the stored vault keys and replays ops against the current trusted set, so AutoFill and the keyboard lose the same entries. | `hush-ffi/src/lib.rs:702` |
| M13 | The Bluetooth presence token is keyed only by the identity's public key. A removed device, or anyone who ever saw a certificate, can recognise the identity's devices indefinitely. | `hush-net/src/link.rs:252` |
| L6 | The link hub's inbound and outbound queues are unbounded; a nearby device that passes the token check can grow them. | `hush-net/src/link.rs` |
| L7 | Secret clips are pruned on a 60 s cycle, so they can live about twice their stated 60 s; SQLite does not overwrite deleted content (`secure_delete` is off, WAL keeps pages). | `daemon.rs:1039`, `hush-store` |
| L8 | macOS pastes file clips by writing them to a temporary directory and never removes them. | `apps/macos/Sources/HushMac/Paster.swift:75` |
| L9 | `hush secret TEXT` and `hush send TEXT` take the content as a command-line argument, visible to other processes and shell history. | `hush-cli/src/main.rs:408` |
| L10 | The iOS app puts pasted clips on the general pasteboard without `localOnly`, so Universal Clipboard may carry them through Apple's servers; passwords do set it. | `apps/ios/Hush/AppModel.swift:266` |
| L11 | The apps offer to save the recovery phrase as a plain text file. | `OnboardingView.swift:101` |

### Checked and fine

- The link layer reassembles frames with bounds checks and runs the same pinned TLS handshake as IP.
- iOS: the keyboard extension has `RequestsOpenAccess: false`; copied passwords expire after 30 s and are local-only.
- macOS and Linux type passwords as key events; the clipboard fallback is marked concealed and cleared after 30 s.
- Android: `allowBackup` is off; the Autofill service fills nothing without the user picking an entry after the
  device credential.
- TOTP validates algorithm, digits and period and keeps the secret zeroised.

## Third pass (Bluetooth drivers, Wi-Fi helper, launchers, approval UI, dependency audit)

From reading the code, plus `cargo audit` 0.22.2 run on the three lockfiles on 2026-12-05.

### Dependency audit

| Lockfile | Result |
|---|---|
| `Cargo.lock` (engine) | **RUSTSEC-2026-0620**, `curve25519-dalek` 4.1.3: scalar multiplication arithmetic bug in the AVX-512 backend; fix is >= 5.1.0. This crate is under every Ed25519 signature Hush makes. Exploitability here was not assessed. Also `basic-toml` unmaintained. |
| `apps/linux/Cargo.lock` | No vulnerabilities. Unmaintained: `zbus_names`, `zvariant`, `zvariant_derive`. |
| `apps/windows/Cargo.lock` | No vulnerabilities. Unmaintained: `bincode`, `chrono`, `pin-utils`, `ttf-parser`, `zbus_names`, `zvariant`, `zvariant_derive`. |

None of this runs in CI (H4).

### Findings

| # | Finding | Where |
|---|---|---|
| M14 | Approving a join is one click on an attacker-named item. The tray menus show "Approve NAME CODE" for any request that arrives, unsolicited, with no confirmation step and no re-authentication. The name comes from the requester, is not length-limited or cleaned, and can imitate a real device. This makes C1 easier and matters even after C1 is fixed. | `apps/macos/Sources/HushMac/AppDelegate.swift:183`, `apps/windows/app/src/tray.rs:120`, `daemon.rs:1297` |
| M15 | Bluetooth puts the unauthenticated join endpoint within radio range. A phone in the foreground accepts any central, gives it the presence token, and opens a link to the engine, which accepts any device key at the TLS layer. Join requests, the pending-slot exhaustion and the stream flooding in M5 therefore need no access to the network. | `apps/android/.../BleLink.kt`, `daemon.rs:246` |
| M16 | Wi-Fi passwords are passed on the command line of `networksetup` and `nmcli`, where other local users can read them from the process list. On Windows, importing saved networks runs `netsh wlan export profile key=clear`, which writes every saved Wi-Fi password in clear to a temp folder; it is removed afterwards, but not if the process dies in between. | `crates/hush-client/src/wifi.rs` |
| L12 | Test hooks ship in release builds: `--drive`, `--selftest`, `--uitest`, `--capturable` (turns off capture exclusion), and environment overrides such as `HUSHMAC_TEST_SAVE_PATH` (redirects where the recovery phrase and exports are saved, with no dialog) and `HUSHMAC_HUSHD_ARGS`. They need same-user access, but they should be compiled out. | `AppDelegate.swift:25`, `AppModel.swift:132`, `apps/windows/app/src/run.rs:38`, `apps/linux/src/main.rs:371` |
| L13 | The apps start whatever `hushd` they find: next to the app first, then anywhere on `PATH` (macOS also `~/.cargo/bin`). On Windows a bare `hushd` also resolves from the current directory. | `DaemonLauncher.swift:6`, `apps/windows/app/src/launcher.rs:10`, `apps/linux/src/main.rs:353` |
| L14 | The Bluetooth driver state (`strangers`, `busy`) and the phone's per-device maps grow with every device seen and are never trimmed. | `hush-daemon/src/ble.rs`, `BleLink.kt` |

### Checked and fine

- The desktop Bluetooth central only links to devices that show this identity's token, and the link then runs the same
  pinned handshake; an untrusted device over Bluetooth gets nothing but the join request.
- The Windows WLAN profile XML escapes the network name and password; external tools are run without a shell, so there
  is no command injection from a synced Wi-Fi entry.
- The daemon log written by the macOS app (`hushd.log`) carries status lines only.

## Fourth pass (management windows, Windows picker, iOS extensions, Wi-Fi QR parser, docs site)

Read in full: `apps/linux/src/manage.rs`, `apps/windows/app/src/manage.rs`, `apps/windows/app/src/app.rs` and
`typing.rs`, the secret-bearing parts of `apps/windows/app/ui/app.slint`, `apps/ios/Hush/BleLink.swift`,
`apps/ios/ShareExtension/ShareViewController.swift`, `apps/ios/Shared/{Outbox,SavedLogins,CredentialExchange,SharedConfig}.swift`,
`apps/ios/Hush/QRScanner.swift`, `crates/hush-vault/src/wifi.rs`, the site config and the guide pages
`identity.md`, `clipboard.md`, `passwords.md`. `pnpm audit` was run on the site. All from reading code; nothing here was
run on a device.

### Findings

| # | Finding | Where |
| --- | --- | --- |
| M17 | The Windows picker types the password into whatever window has focus about 120 ms after it hides. It records the front window when it opens (`self.front`) but never checks it is still in front before typing, so a window that takes focus in between (a chat, a notification that grabs focus) receives the password, and "user, Tab, password" can submit it. | `apps/windows/app/src/app.rs` `hide_then_type`, `typing.rs` |
| M18 | On Windows only the recovery-phrase screen is excluded from screen capture (`is_secret_on_screen` is true for `Screen::Phrase` alone). A revealed password, the one-time code and the Wi-Fi QR are capturable. The Wi-Fi QR (which encodes the password) is drawn as soon as a network is selected, with no reveal step; Linux draws it only on request. | `apps/windows/app/src/manage.rs` `apply_capture`, `login_select`, `show_wifi_qr`; `apps/windows/core/src/flows.rs:53` |
| M19 | Approve acts on a row that can move. Windows approves by list index (`approve(i)`), and both desktop apps rebuild the pending list every 2 s. A requester that withdraws an earlier request shifts the rows under the pointer, so a click meant for one device can land on another. Part of M14: approval needs a confirmation that repeats the code and name. | `apps/windows/app/src/manage.rs` `approve`, `apps/linux/src/manage.rs` `rebuild_devices` |
| L15 | The iOS Share extension copies each shared file into its temporary folder and never deletes the copy after queueing; the outbox then holds a second plain copy in the App Group until the app next opens, including items marked secret. Neither sets a file-protection class. | `ShareViewController.swift` `loadThing`, `Outbox.swift` `enqueue` |
| L16 | Windows writes the recovery phrase and the backup with `std::fs::write` (inherited ACL); Linux uses `0600`. Windows also reads `HUSH_COPY_CLEAR_SECS` in release builds, which lets the environment turn clipboard clearing off (see L12). | `manage.rs` `save_phrase_to`, `export_to_path`, `copy_clear_after` |
| L17 | The iOS peripheral, like Android, links any central that subscribes and keeps an unbounded queue of outgoing frames (`pending`). Covered by M15 and L14; listed so the iOS side is on record. | `apps/ios/Hush/BleLink.swift` |
| L18 | Robustness, not security: the Linux entry dialog calls `vault_code` over IPC on the GTK main thread every second; the Windows one-time-code task retries forever every 5 s if the entry is gone (no ticket check in the error path); the Linux autostart `Exec=` line does not quote a path with spaces. | `apps/linux/src/manage.rs`, `apps/windows/app/src/manage.rs` `start_otp` |
| L19 | The docs site depends on `vitepress` 1.6.4, whose `vite` and `esbuild` have 9 open advisories (1 high, 7 moderate, 1 low). All concern the local dev server, not the built static site. Update `vitepress`. | `site/package.json` |

### Documentation that disagrees with the code (additions)

| Page | Says | Code |
| --- | --- | --- |
| `site/guide/identity.md` | "Approval always asks you to authenticate again." | The Linux and Windows windows and the tray menus approve with one click and no authentication (M14). |
| `site/guide/identity.md` | The identity name "is signed by the identity, so it cannot be forged by another device on the network". | The signature only ties a name to that identity's own key. Anyone can create an identity with the same name and advertise it; the join list would show both alike. With the joining side still accepting any grant (C1, still open), this is the way a new device gets pulled into someone else's network. |
| `site/guide/passwords.md` | "Passwords you copy on purpose are kept out of clipboard history". | On Linux and Windows `hushd` records them as clips (H5). `clipboard.md` does say the flags are only read on macOS. |

### Checked and fine

- Wi-Fi QR parser (`parse_qr`): bounded loops, no panics on malformed input, unknown security types rejected; a scanned
  code only fills the form, and `validate` runs before anything is stored. Nothing joins a network without a tap.
- iOS password generator: system CSPRNG, about 83 bits in the default shape.
- Credential Exchange import: in memory only, no file written.
- Linux: recovery phrase and backup files are created `0600`; secret fields are cleared when dialogs close; the phrase
  screen cannot be replaced by a poll.
- Site: no third-party scripts, fonts or analytics in the config or theme.

### Closing the remaining gaps

- **`curve25519-dalek` RUSTSEC-2026-0620: assessed, not exploitable in Hush as built.** In 4.1.3 the faulty AVX-512
  backend is only compiled on a nightly compiler; every workflow uses `dtolnay/rust-toolchain@stable`, there is no
  `rust-toolchain` file, and no `RUSTFLAGS`, `target-cpu` or backend `cfg` is set anywhere. The crate is reached only
  through `ed25519-dalek` (signatures); the advisory's worst case there is a valid signature being rejected, not a
  forged one accepted. Keep it on the list as a dependency to update once `ed25519-dalek` moves to 5.1, and never
  build releases on nightly.
- **`apps/windows/app/ui/app.slint` and `picker.slint`: read in full.** Passwords, one-time-code setup and passphrases
  use `InputType.password`; the join name and code are plain `Text` (no markup). Nothing beyond M18 and M19. One wording
  conflict: the create screen says "Do not take a screenshot or save them on this computer" and the next screen offers
  "Save to file…".
- **Test drivers** (`apps/windows/app/src/{uitest,selftest}.rs`, `apps/linux/src/{uitest,selftest}.rs`): read for what
  they write and when they run. They write reports, a join code and fixture files to the given output folder, no vault
  secrets. The Linux UI test refuses to run outside CI; the Windows ones run in any build when given `--selftest` or
  `--uitest` (already L12). `HUSHGTK_HUSHD_ARGS` on Linux belongs to L12 too.
- **Generated bindings:** `apps/ios/Generated/` is git-ignored build output of `uniffi-bindgen` (`apps/ios/build-rust.sh`),
  not source in the repository, so there is nothing to audit beyond `crates/hush-ffi`, which was.
- **Translations:** the Polish catalogues (Windows `.po`, Linux table, iOS and macOS `.xcstrings`, Android
  `values-pl`) are complete (one empty `msgstr` is the header; Android omits only `app_name` and `ime_label`), and the
  security statements checked (approve only on a matching code, clipboard clearing, pause, removal) say the same as
  the English. They therefore carry the same inaccuracies listed in the documentation tables.

## Fifth pass (remaining app sources)

Opened in this pass, so that every app source file has been looked at:

- **Android:** both manifests, the XML resources (backup rules, file paths), `HushApplication`, `AppModel`,
  `HushInputMethod`, `FieldParser`, `LoginSaver`, `DevicesScreen`, `OnboardingScreen` in full; `PasswordsScreen`,
  `SettingsScreen`, `ClipsScreen`, `WifiScreen` for every line touching secrets, authentication, files and intents.
- **macOS:** `SystemPasswords`, `Accessibility`, `Hotkeys`, `PasswordGenerator`, the AutoFill extension in full;
  `Popup`, `PasswordsView`, `OnboardingView`, `WifiViews`, `ClipsView`, `DevicesView`, `MainWindow`, `SettingsView`,
  `RootView`, `Client`, `Models`, `Onboarding`, `Display`, `LocalAddresses`, the Share extension for the same kinds of
  line.
- **Linux:** `inject.rs`, `shortcuts.rs`, `wifi.rs`, `tray.rs` in full; `ipc.rs` (types and transport); `ui.rs`,
  `caret.rs`, `model.rs` by function, with the picker's action path read.
- **Windows:** `autostart.rs`, `input.rs` in full; `util.rs`, `capture.rs`, `dialogs.rs`, `main.rs` and the whole
  `core` crate (`display`, `geometry`, `keys`, `formats`, `phrase`, `flows`, `manage`, `model`, `badge`, `i18n`) by
  function, with `display::context`, `manage::removal_text` and `manage::backup_passphrase` read.

"By function" means the signatures and the security-relevant bodies were read, not every line of layout, geometry or
formatting code.

### Findings

| # | Finding | Where |
| --- | --- | --- |
| H6 | Only Android asks for authentication inside the app, and only for reveal, copy, Wi-Fi join and Wi-Fi QR. The macOS, iOS, Linux and Windows main windows reveal and copy passwords, export the vault, approve joins and remove devices with no authentication at all (no `LAContext` or equivalent anywhere outside the two AutoFill extensions). This is H2 seen from the apps: an unlocked, unattended computer gives up the whole vault in two clicks. | `apps/macos/Sources/HushMac/*`, `apps/ios/Hush/*`, `apps/linux/src/manage.rs`, `apps/windows/app/src/manage.rs` |
| M20 | Export is outside Android's own gate. The encrypted export is written with a passphrase chosen at that moment and no authentication, so whoever holds the unlocked phone takes every password in one file while reveal and copy stay locked. Approve and remove device are ungated too. | `apps/android/.../SettingsScreen.kt` (export), `AppModel.approve/remove` |
| M21 | Android Autofill takes the site from the first view node that has a `webDomain`, not from the node (or frame) that holds the password field. On a page with frames from more than one origin, the form can be matched against the wrong site. | `apps/android/.../FieldParser.kt` `walk` |
| M22 | M17 applies to every desktop app, not just Windows: the macOS and Linux pickers also type the password about 120 ms after closing, into whatever has focus, with no check against the app they opened over. Windows even has `util::foreground_root_is`, used only by the self-test. | `apps/macos/Sources/HushMac/Popup.swift` `chooseEntry`, `apps/linux/src/ui.rs:223`, `apps/windows/app/src/app.rs` |
| M23 | When no login matches the site, the macOS and iOS AutoFill extensions list every login (`matching.isEmpty ? all : matching`). That is the moment a look-alike site is asking, and the full list invites filling it. Offer search only after an explicit "show all", with the mismatch stated. | macOS and iOS `CredentialProviderViewController.swift` |
| L20 | Android writes fetched non-text clips to `cacheDir/clips` in plain form and never deletes them. | `AppModel.copy` |
| L21 | The Android recovery-phrase field for restore is an ordinary text field (no password keyboard type, no "no suggestions" flag), so a keyboard may learn or sync the words. The clips keyboard reads clips with no authentication whenever an input view starts; whether that includes the lock screen needs a device. | `OnboardingScreen.kt`, `HushInputMethod.kt` |
| L22 | macOS and Windows main windows are hidden from screen capture only while the recovery phrase is up (M18 covers Windows; macOS `MainWindow.swift:53` is the same). | `MainWindow.swift` |
| L23 | Linux X11 typing borrows a spare keycode for characters not on the layout (`change_keyboard_mapping`), which every X client can observe. X11 offers no protection against key snooping anyway; stated for completeness. The Linux tray lists recent clip previews as menu labels. | `apps/linux/src/inject.rs`, `tray.rs` |

### Documentation correction

"Approval always asks you to authenticate again" (`site/guide/identity.md`) is not true on any platform: no app
authenticates before approving.

### Checked and fine

- Android: `allowBackup="false"` with every backup domain excluded; `AutofillAuthActivity` and the file provider are
  not exported; the two exported services require the system bind permissions; the debug-only `FillTargetActivity` is
  in the debug manifest only; copied secrets are flagged sensitive (API 33+) and cleared after 30 s.
- macOS: copied passwords carry the concealed and transient pasteboard types and clear after 30 s; the AutoFill
  extension refuses silent fills and authenticates before every fill; password generator uses the system CSPRNG; the
  popup panel is always excluded from capture.
- iOS: copied secrets are local-only and expire after 30 s.
- Linux: `nmcli` arguments are passed as an argument vector (no shell); the portal restore token is written `0600`.
- Windows: the autostart command quotes the executable path; the keyboard hook exists only while a picker is open
  and passes modifiers and the app's own injected input through.

## Sixth pass (CLI, client crate, remaining Android and macOS files, test suites)

Read in full in this pass: `crates/hush-cli/src/main.rs`; `crates/hush-client/src/{client,transport,paths,lib}.rs`
and the secret-bearing types in `protocol.rs` and `models.rs`; Android `MainActivity.kt`, `BleLink.kt`,
`SettingsScreen.kt`, `ClipsScreen.kt`; macOS `Popup.swift` (controller in full, views for what they display) and the
`Driver.swift` test driver (what gates it, what it reads and writes). Test suites and CI test scripts were
inventoried and scanned for embedded credentials, downloads and test-only switches that reach shipped code.

### Findings

| # | Finding | Where |
| --- | --- | --- |
| M24 | Windows clients do not check who owns the pipe they talk to. The pipe name is `\\.\pipe\hush-<hash of the data folder path>`, which anyone can compute, and pipe names are machine-wide. A process that creates that pipe before `hushd` (another account on a shared PC, or anything started earlier in the session) receives whatever the app or CLI sends: new passwords, the backup passphrase, the recovery phrase on restore. `hushd` itself then fails to start (`first_pipe_instance`), which looks like "Hush is not running". Verify the server's owner SID on connect, and see M8 for the server side. | `crates/hush-client/src/transport.rs` (Windows `call`), `paths.rs` |
| M25 | The desktop pickers narrow the list by words in the front window's title, and a web page chooses its own title. A page titled to contain a service name gets that service's logins pre-selected, and one key press (Return, or a bare digit 1 to 9 on macOS when the search is empty) types the password into it. The chip shows the matched word, not a verified site. | `apps/macos/Sources/HushMac/Popup.swift` `setEntries`, `handle`; `apps/windows/core/src/display.rs` `context`; `apps/linux/src/model.rs` `entry_matches_context` |
| M26 | The Android release in CI is a debug build (H4), and `FLAG_SECURE` is skipped when `BuildConfig.DEBUG` is true (`MainActivity.setSecure`, `AutofillAuthActivity`). So the shipped Android app does not keep passwords out of screenshots, screen recording or the recents thumbnail. The release build type also has minification off and no signing config. | `apps/android/app/build.gradle.kts`, `MainActivity.kt:50`, `AutofillAuthActivity.kt:48` |
| L24 | `hush secret TEXT` and `hush send TEXT` accept the secret as an argument, so it lands in shell history and the process list (the prompt form exists; the argument form should be refused for `secret`). `HUSH_PASSPHRASE` supplies passphrases and the recovery phrase from the environment. `hush vault export` accepts any non-empty passphrase, while the apps require 8 characters. | `crates/hush-cli/src/main.rs` |
| L25 | The CLI prints names from the network straight to the terminal: device and identity names from mDNS (`hush discover`), device names, clip previews. A device on the LAN can put terminal escape sequences in its advertised name. Join request names are now cleaned (C1 fix); the others are not. | `crates/hush-cli/src/main.rs` |
| L26 | `IpcReq` derives `Debug`, and its `Restore`, `VaultExport` and `VaultImportEncrypted` variants carry the recovery phrase and passphrases. Nothing logs it today, and the existing test only covers `VaultAdd`. | `crates/hush-client/src/protocol.rs:6` |
| L27 | Android decodes image clips of any size on the list screen (`BitmapFactory.decodeByteArray`, up to the 100 MB cap), which can exhaust memory. Android's password gate is skipped when the phone has no lock screen (stated in the code, not in the app). | `ClipsScreen.kt`, `MainActivity.authenticate` |

### Corrections to earlier entries

- L12: the macOS and iOS test hooks (`--drive`, `Driver.swift`, `ReaderCheck.swift`, the debug settings) are inside
  `#if DEBUG` and are not in release builds. The Windows `--selftest`/`--uitest` flags, `HUSH_COPY_CLEAR_SECS`, and the
  Linux `HUSHGTK_HUSHD_ARGS` are unconditional.
- M22: confirmed in the macOS code: `PopupController` stores the front app (`front`) when it opens and never uses it
  again before typing.

### Test suites

24 test files and scripts outside the unit tests (about 3,000 lines, plus the Rust integration tests). They contain no
real credentials or keys (fixtures such as `fakepw-1`, `demo-wifi-pass`), download nothing, and use throwaway data
directories (`HUSH_HOME`). They were not reviewed for how well they cover the product, with one exception: before
this review there was no test for key rotation followed by a restart, for a removed device's entries after a restart,
or for a joiner trying to choose its code, which is why C1 to C3 went unnoticed. Those three now have tests.

## Seventh pass (helper, view and model files read in full; test coverage)

Read in full in this pass (every line, including layout and formatting code):

- **macOS:** `Popup.swift` (rest), `main.swift`, `RootView`, `SettingsView`, `Theme`, `PasswordsView`, `DevicesView`,
  `MainWindow`, `OnboardingView`, `ClipsView`, `WifiViews`, the Share extension, and all of HushKit (`Client`,
  `Onboarding`, `Display`, `LocalAddresses`, `Geometry`, `CredentialExchange`, `Models`, `MeshMark`), and the rest of
  the `Driver.swift` test driver.
- **Linux:** `ui.rs`, `caret.rs`, `model.rs`, the rest of `ipc.rs`.
- **Windows:** the whole `core` crate apart from its unit tests (`display`, `keys`, `model`, `flows`, `phrase`,
  `formats`, `geometry`, `badge`, `i18n`, `manage`), and `util.rs`, `dialogs.rs`, `capture.rs`, `main.rs`.
- **Android:** `PasswordsScreen.kt`, `WifiScreen.kt`, `Format.kt`.
- **iOS:** `AppModel`, `PasswordsView`, `OnboardingView`, `SettingsView`, `DevicesView`, `HushApp`, `IdentitySync`,
  `ReaderCheck`, `WifiViews`, `ClipsView`, `RootView`, `BonjourDiscovery`, `BonjourRecord`, and the keyboard extension.

### Findings

| # | Finding | Where |
| --- | --- | --- |
| M27 | The backup passphrase rule lives in some of the apps, not in the engine. `export_encrypted` accepts any string, including an empty one. The iOS export dialog has one field, no minimum length and no repeat, and its Export button is always enabled, so a backup can be written with an empty passphrase or with a typo nobody can reproduce. The CLI accepts any non-empty passphrase. With the weak key-derivation settings in M10, a short passphrase gives little protection to a file that holds every password. Enforce the rule in `hush-vault`. | `crates/hush-vault/src/lib.rs:126`, `apps/ios/Hush/SettingsView.swift`, `crates/hush-cli/src/main.rs` |
| L28 | The phone apps cannot tell a secret clip from an ordinary one: `ClipInfo` in the FFI has no `secret` field. The iOS and Android keyboards label each chip with the clip's own text, so a secret that is cached on the phone (one sent from it, or fetched) is shown in the keyboard strip until it expires. The desktop apps show "Secret" instead. | `crates/hush-ffi/src/lib.rs` `ClipInfo`, `KeyboardViewController.swift` `chip`, `HushInputMethod.kt` |
| L29 | iOS: the recovery-phrase screen has no capture protection and "Save to file…" uses the system exporter, which offers iCloud Drive, while the macOS screen says never to store the words in the cloud. Swiping a login deletes it from every device with no confirmation. Fetched file clips are written to the temporary folder under the sender's file name (not cleaned of path separators) and never removed. | `apps/ios/Hush/OnboardingView.swift`, `PasswordsView.swift`, `AppModel.copy` |
| L30 | The macOS "open website" button passes the stored URL to `NSWorkspace.open` whatever its scheme, so an entry synced from another device can launch any registered URL handler when clicked. Allow `http` and `https` only. | `apps/macos/Sources/HushMac/PasswordsView.swift:142` |
| L31 | More types that hold secrets and derive `Debug`: the Linux `ipc::Entry` (password, one-time-code setup) and the Windows `PopupModel` (`revealed` passwords). Nothing prints them today. Same family as L26. | `apps/linux/src/ipc.rs`, `apps/windows/core/src/model.rs` |

### Additions to earlier findings

- **M7 (site matching):** `Fmt.host` on Android and its iOS twin cut the host at the first `:` after the scheme, so
  `https://bank.com:x@evil.example/` is read as `bank.com`. Browsers do not report such a domain to Autofill, so
  this matters for stored URLs, not for the page being filled.
- **M14 (approval):** macOS posts a system notification for every join request, titled with the requester's chosen
  name, and remembers every code it has announced without limit.
- **M18 (capture and QR):** macOS and iOS also draw the Wi-Fi QR (which encodes the password) as soon as a network is
  opened. Only Android and Linux wait for a tap.
- **M22 (typing into the wrong window):** the macOS test driver has the check the product lacks. `Driver.ownsKeyboard`
  refuses to type unless the intended window is frontmost, "rather than spill into another app".
- **M25 (picker trusts the window title):** Linux matches if the window title merely contains an entry's title
  (`entry_matches_context`), and all three desktops pick a row on a bare digit key while the search box is empty.

### Checked and fine

- macOS `HushClient`: plain Unix-socket round trip, path length checked before copying into `sockaddr_un`.
- Recovery-phrase checks on macOS (`RecoveryPhrase`) and Windows (`phrase.rs`, BIP39 checksum verified locally before
  anything is sent).
- Windows `png_to_dibv5` and `qr_rgba` check sizes before indexing; `parse_address` uses the standard parsers.
- iOS `BonjourRecord`: the device key must be 64 hex digits; socket addresses are length-checked before being read.
- Android QR-from-image decoding downsamples large pictures before decoding.
- Phone and desktop phrase screens all require the "I wrote it down" tick before continuing.

### Test coverage

Counted: 95 Rust tests in the engine crates (core 20, net 9, store 7, vault 15, keystore 6, daemon 22, ffi 6,
client 10, cli 0), about 100 test functions in the apps, plus the UI drivers.

Well covered: signature and certificate checks, op-log convergence (property test), encryption round trips and
tampering, trust enforcement on the wire, storage at rest, the join happy path, key rotation and removal (now
including restarts), clip transfer.

Not covered, and each maps to a finding:

| Area with no test | Finding |
| --- | --- |
| Local control channel: socket permissions, pipe ownership, who may call what | H2, M8, M24 |
| Far-future timestamps in ops | M4 |
| Flooding: many joins, many links, oversized messages | M5, M15, L14 |
| Clipboard watcher skipping marked or self-written content on Linux and Windows | H5 |
| Clip announcements from a removed device | C3 area |
| Site matching against look-alike and suffix domains (the existing tests assert the current suffix rule) | M7, M21, M23 |
| Backup passphrase rules in the engine; wrong-passphrase import at the engine level is covered only through the macOS driver | M27 |
| Any authentication gate | H6 |
| Parsers under hostile input (CSV, `otpauth`, `WIFI:`, frame decoding): no fuzz or property tests | general |
| The CLI | L24, L25 |

## Eighth pass (tests, test drivers, theme code and translation tables, read line by line)

Read in full in this pass:

- **Rust tests:** every `#[cfg(test)]` module in `crates/` (client, core, daemon, ffi, keystore, net, store, vault)
  and both integration suites (`crates/hush-daemon/tests/e2e.rs`, `ipc.rs`); the unit tests of the Windows `core`
  crate and of `apps/linux/src/i18n.rs`.
- **App tests:** macOS `HushKitTests.swift`, `RenderTests.swift`, `verify-window.sh`; iOS `HushTests/*` and
  `HushUITests/*`; Android `src/test/*`, `src/androidTest/*` and the debug-only `FillTargetActivity`.
- **Test drivers and CI scripts:** `apps/windows/app/src/{selftest,uitest}.rs`, `apps/linux/src/{uitest,selftest}.rs`,
  `apps/linux/tests/{ci-selftest,ci-ui}.sh`, `apps/android/tests/ci-emulator.sh`.
- **Theme and artwork:** iOS `Theme.swift`, `MeshMark.swift`, `Models.swift`, `Formatting.swift`; Android
  `Theme.kt`, `Mesh.kt`; `apps/windows/app/ui/picker.slint`.
- **Translation tables:** iOS and macOS `Localizable.xcstrings` and `InfoPlist.xcstrings`, Android `strings.xml`
  (English and Polish), `apps/windows/i18n/pl.json`, `hush-win.po`, `apps/linux/src/i18n_table.rs` and `i18n.rs`.

Also done: `cargo build --release -p hush-daemon -p hush-cli` and `swift build` in `apps/macos` both succeed with the
C1 to C3 fixes in the tree. The macOS app was built, not launched.

### Findings

| # | Finding | Where |
| --- | --- | --- |
| L32 | The Windows self-test is destructive and ships in release builds. `hush-win --selftest` force-kills every `notepad.exe` on the machine (`taskkill /F /IM notepad.exe`), overwrites the clipboard, shortens clipboard clearing, and writes the first login's title and user name into its report. `--uitest` rewrites the per-user autostart Run key (it puts the old value back). Both should be compiled out of release builds, as the macOS driver is. Extends L12. | `apps/windows/app/src/selftest.rs` (`Target::drop`, `run`), `uitest.rs` `settings` |

### Additions to earlier findings

- **M23 (AutoFill offers logins for other sites):** the Android picker always lists every login, with matching ones
  sorted first and labelled "Matches this site" (`AutofillAuthActivity.kt:64`). The Android test
  `pickerAnswersAFillRequest` fills a login saved for a web site into the package `com.example.app` and expects it
  to work.
- **L20 (fetched files left behind):** Windows writes pasted file clips to `%TEMP%\hush-paste` under the sender's
  file name (reduced to its last path component) and never deletes them (`apps/windows/app/src/clipboard.rs:184`).
- **M25:** the Linux picker's hint line says "⌃1–9 pick", but a bare digit also picks while the search is empty.

### What the tests show about coverage

- **The Android authentication gate is never exercised.** `EndToEndTest` and `AutofillTest` both note that the emulator
  has no lock screen, so the gate "has nothing to ask". There is no test with a secured device.
- **Site-matching tests pin the permissive rule.** iOS `testAutoFillMatchingSameSiteAndSubdomains` and Android
  `FmtTest.matches` assert that a login saved for `github.com` matches `api.github.com` and the reverse (M7).
- **The "secrets never appear in debug output" test covers `VaultAdd` only**, not the requests that carry the
  recovery phrase or a passphrase (L26).
- **`hush-net/src/frame.rs` has no tests**, so the 16 MB message cap and malformed-frame handling are untested.
- **Removal is tested for the removed device and for new data**, and now for restarts; nothing tests a clip
  announcement arriving from a removed device.
- **Good practice worth keeping:** the Linux CI script checks that the recovery words never appear in any log; the
  Linux and Android drivers refuse to run outside CI; fixtures are fake throughout; the macOS render tests never show
  a window.

### Translations

The Polish text matches the English in every table read, including all the security statements (approve only on a
matching code, clipboard clearing, pause, removal, backup passphrase, recovery phrase warnings). Two wording notes,
both present in English as well: Android and Linux say "Nothing leaves your devices", and the iOS local-network
prompt says "Nothing leaves your network", while Hush also syncs over VPN addresses and Bluetooth.

## Ninth pass (entitlements, build and CI configuration, manifests, READMEs, site pages, git history)

Read in full in this pass: every Apple entitlements file and `Info.plist` (iOS app and three extensions, macOS app
and two extensions); `apps/macos/project.yml`, `build-app.sh`, `scripts/release-mac.sh`; the signing and target
settings of `apps/ios/project.yml`; the Android Gradle files and `build-rust.sh`; all six CI workflows other than
`release.yml` (read in the first pass); every `Cargo.toml`; `apps/windows/app/build.rs`; the Windows CI scripts
(`selftest.ps1`, `uitest.ps1`); `apps/ios/screenshots/take.sh`; the root and per-app READMEs; `BRIEF.md`; the English
site pages (`index`, `guide/index`, `security`, `getting-started`, `tour`, `apps`, `screenshots`) and the Polish
`security`, `identity` and `clipboard` pages. The helper Python scripts (icons, translation tables) were checked for
what they import, run and write. The git history (177 commits, all branches) was scanned for committed secrets.

### Findings

| # | Finding | Where |
| --- | --- | --- |
| M28 | Build inputs are not pinned, beyond what H4 lists. Third-party actions run by tag in jobs that build what users install (`dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`, `gradle/actions/setup-gradle@v4`, `reactivecircus/android-emulator-runner@v2`, `actions/upload-artifact@v4`); `linux-app.yml` has no `permissions:` block and an unpinned checkout; `cargo install cargo-ndk` takes whatever version is current; the Android project has no Gradle wrapper and no dependency verification file, so the Gradle version and every Maven artefact are trusted as downloaded. | `.github/workflows/*.yml`, `apps/android/` |
| M29 | The app workflows do not run on `main`. `linux-app`, `windows-app` and `windows-ui` trigger only on their feature branches (and by hand), and `ci.yml` runs only when `crates/**` changes. A change to `apps/linux` or `apps/windows` merged to `main` is not built or tested there. Android does run on `main`. | workflow `on:` blocks |
| L33 | The iOS keyboard extension is given the shared Keychain group, so the process that draws clip chips inside other apps can read the identity seed and every vault key, though it only needs the database key. A key store split by purpose would let the keyboard hold less. | `apps/ios/KeyboardExtension/Keyboard.entitlements`, `HushReader` |
| L34 | No release profile hardening in the engine workspace: integer overflow checks are off in release builds, which is what lets the clock arithmetic in M4 wrap silently. `hush-net` enables the `tls12` feature of `rustls` although QUIC only speaks TLS 1.3. The Linux app enables `ashpd` features it does not use (`screencast`, `clipboard`). | root `Cargo.toml`, `crates/hush-net/Cargo.toml`, `apps/linux/Cargo.toml` |
| L35 | `hush-win --launch-test` is a third test entry point in release builds (see L12, L32). | `apps/windows/ci/selftest.ps1`, `run.rs` |
| L36 | The iOS app declares `ITSAppUsesNonExemptEncryption = false` while shipping its own encryption (XChaCha20-Poly1305, SQLCipher with OpenSSL, TLS). This is an export-compliance statement to confirm before App Store distribution, not a security defect. | `apps/ios/Hush/Info.plist` |

### Documentation that disagrees with the code (additions)

| Claim | Where | Reality |
| --- | --- | --- |
| "Approving, removing devices, exporting, and revealing the recovery key always require re-authentication." | `BRIEF.md` | None of the five apps authenticates before any of these (H6). |
| The vault key is "wrapped per device by a key held in the OS store; local unlock via biometrics or passphrase". | `BRIEF.md` | Vault keys are stored directly in the key store; there is no unlock step (H2). |
| Clip announcements are "a signed record". | `BRIEF.md` (clip sync), `site/guide/clipboard.md` and its Polish twin | The same `BRIEF.md` (known gaps) and the README say they are not individually signed, which is what the code does. |
| "anything a password manager marks as concealed is never recorded" | `site/guide/getting-started.md` step 4 | True on macOS only; `tour.md` and `clipboard.md` say so correctly. |
| `hush secret "tok_abc123"` as the way to send a secret | `getting-started.md`, `tour.md` | Works, and puts the secret in shell history and the process list (L24). The prompt form is safer and undocumented. |
| A join request appears "as a notification" | `getting-started.md` step 3 | macOS (installed app) and Linux only; the Windows README says there is no toast. |
| Per-app deny list, a lock shortcut, Tailscale local API, address gossip | `BRIEF.md` | Not implemented. The last two are listed as known gaps; the first two are not. |

The READMEs are candid and agree with this review where they overlap: the Android README lists the lock-screen gate and
the release build (screenshot protection) as not verified, the Linux README says `hushd` has no lock command, and the
root README states that every device holds the identity key and that a removed device keeps it.

### Checked and fine

- **Entitlements are minimal.** iOS keyboard: `RequestsOpenAccess` is false. macOS extensions are sandboxed; the Share
  extensions hold only the App Group. Hardened runtime is on for the macOS app and the bundled `hushd` and `hush`.
  The macOS main app is not sandboxed, which typing into other apps requires.
- **Release builds exclude the macOS and iOS test hooks**: nothing in `project.yml` defines `DEBUG` for Release.
- **Android manifest and Gradle:** covered in the fifth pass; no cleartext or network configuration to review, since
  the app makes no HTTP requests.
- **Helper scripts** only read and write files inside the repository; none runs a subprocess or opens a network
  connection. The Kotlin bindings are patched by a regular expression that fails loudly if it does not match once.
- **Git history:** no private keys, tokens, certificates, environment files or recovery phrases in any commit on any
  branch. The recovery words visible in `apps/windows/screenshots/window-recovery-words.png` belong to an identity
  created and discarded on a CI runner, as its README says.
- **The Polish site** mirrors the English page for page and line for line, with the same statements.
- **Image metadata:** only pixel dimensions and colour space.

### Limits of this review

What was read, and how:

- **Engine crates** (`hush-core`, `hush-net`, `hush-store`, `hush-vault`, `hush-keystore`, `hush-daemon`, `hush-ffi`):
  read in full in the first three passes, where the C1 to C3 probes were also run. Their test modules were read in
  the eighth pass.
- **CLI, client crate, app sources, tests, test drivers, theme code and translation tables:** read in full in
  passes four to eight, as listed at the head of each.
- **Entitlements, manifests, build and CI configuration, READMEs and site pages:** read in the ninth pass (the
  release workflow and install scripts in the first).
- **Not audited:** git-ignored build output (`apps/ios/Generated/`) and the source of third-party dependencies.

What this review does not provide, or provides only in part:

- **Device testing.** Nothing was run on real Windows, Linux, iOS or Android devices, and it cannot be from this
  machine. Platform behaviour (Keystore, Keychain groups, clipboard markers, Bluetooth, capture exclusion, focus
  timing, named-pipe ownership) is as the code states it. The findings that most need a device are H5, M15, M17/M22,
  M18, M21, M24, L15, L21 and L28.
- **App builds of the fixes on every platform.** Done here, with the C1 to C3 fixes in the tree:
  - Rust workspace tests: 91 passing.
  - Release engine binaries (`hushd`, `hush`): build.
  - macOS app (`swift build`): builds. Not launched.
  - iOS: the engine builds for device and simulator (`apps/ios/build-rust.sh`), the Swift bindings regenerate, and
    the app with its keyboard, AutoFill and Share extensions builds for the arm64 simulator (`xcodebuild`, unsigned).
    Not installed or run.
  - Windows app: `cargo check --target x86_64-pc-windows-msvc` passes (type-checked, not linked or run).

  Not done: the Android app (no NDK on this machine) and the Linux app (needs GTK on Linux) were not built, and no
  two real devices have been paired on the new join exchange. The fixes change no interface the apps use (`git diff`
  shows no change to the exported FFI signatures, to `hush-daemon/src/ipc.rs` or to `hush-client`). The fixes are
  not committed.
- **Binary assets** (88 PNG, 7 SVG, 2 WebP, 2 raw icon files tracked in git) were scanned, not viewed one by one:
  no scripts or external references in the SVGs, no keys or certificates in the tree, and the only image metadata
  is pixel dimensions and colour space in the iOS and one Android screenshot.
- **Third-party dependencies** were checked against advisory databases, not read. Rust: `cargo audit` on the three
  lockfiles (378, 164 and 547 packages). Docs site: `pnpm audit`. Android: the direct Maven dependencies with pinned
  versions (`jna` 5.15.0, `zxing` 3.5.3, `junit` 4.13.2, `activity-compose` 1.9.3, `core-ktx` 1.15.0,
  `lifecycle` 2.8.7, `uiautomator` 2.3.0) were queried against OSV and have no known advisories; the Compose
  libraries take their versions from the BOM `2024.12.01` and Android's transitive dependencies were not resolved.
  Swift: the macOS and iOS apps have no third-party packages. Reading the source of several hundred dependencies is
  outside what this review does.

### What would finish this

1. Run the device checks listed above on one machine per platform, including the unlock prompts (Touch ID,
   Face ID, Windows Hello, polkit), and the Android release on a real phone.
2. Pair two devices on the new versions and settle a mutual removal with the words.
3. The owner's items under "Left open": the Android release key, and the French (ANSSI) declaration if Hush is to be offered in France.
