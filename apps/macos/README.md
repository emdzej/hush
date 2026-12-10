# Hush for macOS

A menu-bar app (SwiftUI + AppKit, no web technology) that puts Hush's clipboard and passwords under global
hotkeys, with a small picker that opens **at the text caret** of the app you are typing in.

It is a thin client: `hushd` (the Rust daemon) does the syncing and the cryptography, and the app talks to it
over the local control socket (`~/Library/Application Support/Hush/hushd.sock`, or `$HUSH_HOME/hushd.sock`).
If `hushd` is not running, the app starts the one bundled next to it (or found on `PATH`).

## The Hush window

"Open Hush…" in the menu (or the Dock icon while it is open) shows a normal macOS window: a full-height sidebar with
the traffic lights on it, and the section title in the unified toolbar. It uses the system look (system materials,
colours, list and form styles, light and dark); the brand is only the accent colour and the app icon. Needs macOS 14.

![Recovery phrase screen](screenshots/onboarding-recovery-phrase.png)

- **First run** (shown automatically while this Mac has no identity):
  - *Create identity*: shows the 24 recovery words in a numbered grid. There is no copy button and no "Save to file": the
    words go on paper, because a file can be copied or synced unnoticed. The words are shown only once. You must tick
    "I wrote down these 24 words" to continue. While they are on screen
    the window is excluded from screen capture, and closing the window asks first.
  - *Join a network*: lists your other devices found on the network (and a manual `host:port` field for VPNs), shows the
    6-digit code to compare, and waits for approval. Denied, timed out and failed joins say so and offer a retry.
  - *I lost all my devices*: restore from the 24 words (checked for count and spelling before anything is sent).
    Passwords come back from a daily backup (Settings > Backups > Restore from Backup…, then the 24 words) or from a
    passphrase-encrypted export (Passwords > More > Import a Hush backup).
- **Clips**: search, send the clipboard or a file, open one to fetch it from the other device, copy, save, pin; images
  show inline; on-demand and offline states are shown.
- **Passwords**: search, add, edit, delete (with confirmation), reveal and copy (copied passwords are flagged
  concealed and clear after 30 s), generate a password; import an Apple Passwords CSV (with a reminder to delete it);
  export and import a passphrase-encrypted backup (passphrase entered twice, file written owner-only).
- **Devices**: this device and the others (connected or offline); join requests with the code and Approve / Deny,
  badged in the sidebar and the menu bar, with a notification when one arrives (installed app only); remove a device
  after an explanation of what removal does and does not do; connect by address.
- **Settings**: pause recording, the shortcuts, Accessibility status with a button to System Settings, open at login
  (installed app only), about.

## Hotkeys

| Keys | Action |
|---|---|
| ⌥⌘V | Paste the newest clip copied on another device |
| ⌥⇧⌘V | Open the clips picker (last 24 h, search, ⌘P pins) |
| ⌥⌘P | Open the credentials picker |

In a picker: ↑ ↓ move, ↵ chooses, esc closes, `1`–`9` pick a row directly while the search is empty (⌘1–⌘9 always),
and typing searches. In the credentials picker ↵ types the password, ⇥ types the username, a Tab, then the password,
⌘U types only the username, ⌘R reveals the highlighted password for 10 s, ⌘C copies it (cleared after 30 s),
and ⌫ on an empty search drops the context chip (the app or site name that narrowed the list).

The combinations are constants in `Sources/HushMac/Hotkeys.swift`; there is no settings UI yet.

## What it does and does not do to the app in front

- The picker is a **non-activating panel**: it takes keystrokes but Hush never becomes the active app, so the app
  you were typing in keeps focus and its text field keeps its selection.
- Clips are pasted by putting the content on the pasteboard, sending ⌘V, then restoring what was there before
  (~300 ms). The temporary item is flagged transient so clipboard managers skip it.
- Passwords are **typed as key events**, never put on the pasteboard, so they cannot show up in clipboard history.
  The password is requested from `hushd` at the moment you choose it, not when the list is shown.
- The panel is excluded from screen capture and recording (`sharingType = .none`).

## Permissions

| Permission | Needed for | Without it |
|---|---|---|
| **Accessibility** (System Settings > Privacy & Security > Accessibility) | placing the picker at the caret, reading the window title for the context chip, sending ⌘V, typing passwords | the picker opens at the mouse pointer; clips are left on the clipboard for a manual ⌘V; passwords cannot be typed. The menu shows a warning with a button that opens the settings pane |

**Input Monitoring is not needed**: the hotkeys use Carbon's `RegisterEventHotKey`, which does not read the keyboard,
and posting events needs only Accessibility. No Screen Recording, Automation or Full Disk Access.

## Build and run

```sh
cd apps/macos
swift build            # debug build of the app
swift test             # unit tests (IPC decoding, socket client, geometry, filtering)
./build-app.sh         # release Xcode build (project.yml via xcodegen): build/Hush.app with the AutoFill
                       #   and Share extensions, hushd and hush, signed with the team in project.yml
open build/Hush.app
```

`HUSH_BIN_DIR=/path ./build-app.sh` takes `hushd` and `hush` from another directory; `OUT=dist` changes the output.
Xcode must be signed in to that team's account. `UNSIGNED=1` makes an ad-hoc signed bundle instead (the
extensions need the team signature and App Group to load). `APPSTORE=1` is the distribution build: Xcode archives
it, signs it for the Mac App Store and uploads it to App Store Connect (`APPSTORE_UPLOAD=0` exports the `.pkg`
instead). `DEVELOPER_ID=1` still makes a Developer ID signed, notarised copy for testing outside the store; it is no
longer released.

## The App Sandbox

The Mac App Store requires it, so the app, its extensions, and `hushd` and `hush` inside the bundle (which inherit
the app's sandbox, `App/Helper.entitlements`) all run sandboxed, with network, Bluetooth and user-selected files:

- Data lives in the app's container (`~/Library/Containers/pl.emdzej.hush/Data/Library/Application Support/Hush`);
  the extensions reach `hushd` through the socket in the App Group, as before. The bundle ID is the iPhone app's,
  `pl.emdzej.hush`, so one purchase covers both (universal purchase).
- `hushd` keeps its keys in the login keychain under the service `pl.emdzej.hush`, apart from a command-line
  `hushd`'s `app.hush`, so neither ever asks for the other's items.
- Backups: `hushd` writes them in the container; a folder chosen in Settings is kept as a security-scoped bookmark
  and the app copies each new backup there (`BackupFolder.swift`).
- Quitting the app stops `hushd` (App Review 2.4.5).
- Not in the app: joining a Wi-Fi network and reading the Mac's saved Wi-Fi passwords (`networksetup` and the
  system keychain are out of reach). Apple Passwords' export brings saved networks in; the command line
  (`hush wifi join`, `hush wifi import`) still does both.

Accessibility is granted to a specific app identity, so re-signing or moving the bundle may require granting it again.

## Layout

| Path | What |
|---|---|
| `Sources/HushKit` | Everything testable without a window server: models, socket client, display text, context filter, geometry |
| `Sources/HushMac` | The app: status item and menu, hotkeys, popup panel and views, Accessibility anchoring, paste and typing |
| `Tests/HushKitTests` | Unit tests, including a round trip over a real Unix socket against a fake `hushd`, phrase / address / passphrase validation, join-state logic |
| `Tests/HushMacTests` | Renders the real window views offscreen (a window that is never shown; the app never activates) |
| `Tests/verify-window.sh` | Drives the real window against real `hushd` processes through the accessibility tree (see below) |

## Debug flags (hidden)

```sh
HUSH_HOME=/tmp/x .build/debug/HushMac --show clips|passwords [--snapshot out.png] [--capturable] [--hold 3]
HUSH_HOME=/tmp/x .build/debug/HushMac --ax-dump      # what Accessibility reports for the frontmost app
HUSH_HOME=/tmp/x .build/debug/HushMac --dump-menu    # print the menu contents
HUSH_HOME=/tmp/x .build/debug/HushMac --selftest     # drive the real hotkeys against TextEdit (see below)
.build/debug/HushMac --render login-form --out /tmp/r   # draw a sheet offscreen (light and dark PNGs)
HUSHMAC_ASSUME_UNTRUSTED=1 ...                       # behave as if Accessibility were not granted
HUSHMAC_HUSHD_ARGS="--keystore file --no-mdns"       # extra arguments when the app launches hushd
```

`--selftest` needs TextEdit frontmost with a document open and Accessibility granted to the terminal you run it from.
It posts the real hotkeys and keystrokes, types fake test credentials, reads TextEdit's text back through
Accessibility, and saves and restores your clipboard. Seed `hushd` first (a login whose title contains "github",
and a remote clip containing `https://example.com/pricing`); see the checks in `AppDelegate.selftest()`.

## What has been verified

Verified in a live run (debug build, real `hushd` processes with file key stores under `/tmp`, nothing in the login
Keychain; `Tests/verify-window.sh`, which presses and types into the real controls through the accessibility tree):

- **Create identity, then approve a device from the app: 26 of 26 checks.** Phrase screen with 24 numbered words and no
  copy control, window excluded from capture while it is up and restored after, Continue disabled until the box is
  ticked, no Save to file control, phrase
  dropped from memory, identity created in the daemon; a second device's join request appears under Devices, the code in
  the app equals the code on the other device, the sidebar badge shows, Approve lets it in, two devices are listed.
- **Day to day: 52 of 52 checks.** Add (Generate, 20 characters), masked detail that does not expose the password,
  Reveal, Copy flagged concealed, Edit in place, Delete with Cancel and confirmation, Apple Passwords CSV import,
  encrypted export (mismatch and too-short passphrases refused, file owner-only, no plaintext), wipe and re-import
  (wrong passphrase refused, right one restores all six with their passwords), send clipboard text, send a file, receive
  an on-demand clip from another device and fetch it, Copy, remove a device (Cancel keeps it; Remove bumps the key
  epoch), pause and resume reaching the daemon.
- **Join an existing network found by mDNS: 11 of 11 checks.** Join disabled for a missing or malformed address, the
  other device found by name over real mDNS, the code equals the approving device's, approval moves the app into the
  main window.

Verified without a live window (these run in `swift test` and never show a window or activate the app): the HushKit
logic (37 tests), and that every screen lays out and draws (offscreen renders of the welcome, phrase and each main
section, light and dark).

**Not verified, and why:**

- **Restore from the phrase through the UI.** One live run got as far as the short-phrase message ("3 of 24 words") and
  the disabled Restore button, then the step "a 24-word phrase can be submitted" failed and the run was stopped before I
  could find out whether the app or the driver was at fault (a suspect: select-all-and-replace in the phrase box).
  Phrase validation itself is unit-tested; the full flow (bad-checksum refusal, the real phrase restoring the same
  network) has not been seen working.
- **The final window chrome in a live run.** The full-height sidebar with traffic lights on it and the title in the
  toolbar was built last; a live run showed the traffic lights over content with a transparent title bar and the
  toolbar items working, and offscreen renders show the toolbar row, but no live screenshot of the sidebar rows
  with the final chrome exists, and offscreen renders do not draw the source-list rows.
- **Notifications, open at login, Print/Save panels, real file dialogs**: file panels were replaced by test hooks
  (`HUSHMAC_TEST_OPEN_PATH` / `HUSHMAC_TEST_SAVE_PATH`); notifications and login items need the installed app and were
  not exercised.
- Light and dark were only compared in offscreen renders; macOS earlier than 14; multiple displays; VoiceOver.

## Known gaps

- Hotkeys are not configurable (they are listed in Settings).
- The popup has a fixed height (six rows), so a short list leaves empty space.
- Clips are text, with image and file paste implemented in the app but untested until `hushd` produces those clips.
- Strings holding revealed passwords are Swift `String`s and cannot be reliably zeroed from memory.
- Caret placement depends on the target app exposing it through Accessibility; apps that do not (some terminals,
  custom-drawn editors) fall back to the focused element's frame, then to the mouse pointer.
