# Hush for macOS

A menu-bar app (SwiftUI + AppKit, no web technology) that puts Hush's clipboard and passwords under global
hotkeys, with a small picker that opens **at the text caret** of the app you are typing in.

It is a thin client: `hushd` (the Rust daemon) does the syncing and the cryptography, and the app talks to it
over the local control socket (`~/Library/Application Support/Hush/hushd.sock`, or `$HUSH_HOME/hushd.sock`).
If `hushd` is not running, the app starts the one bundled next to it (or found on `PATH`).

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
./build-app.sh         # release build, assembles build/Hush.app (icon, Info.plist, hushd and hush from
                       #   ../../target/release if built, ad-hoc code signature)
open build/Hush.app
```

`HUSH_BIN_DIR=/path ./build-app.sh` takes `hushd` and `hush` from another directory; `OUT=dist` changes the output.
The ad-hoc signature is enough to run locally. Distributing it needs a Developer ID signature and notarisation.

Accessibility is granted to a specific app identity, so re-signing or moving the bundle may require granting it again.

## Layout

| Path | What |
|---|---|
| `Sources/HushKit` | Everything testable without a window server: models, socket client, display text, context filter, geometry |
| `Sources/HushMac` | The app: status item and menu, hotkeys, popup panel and views, Accessibility anchoring, paste and typing |
| `Tests/HushKitTests` | 26 unit tests, including a round trip over a real Unix socket against a fake `hushd` |

## Debug flags (hidden)

```sh
HUSH_HOME=/tmp/x .build/debug/HushMac --show clips|passwords [--snapshot out.png] [--capturable] [--hold 3]
HUSH_HOME=/tmp/x .build/debug/HushMac --ax-dump      # what Accessibility reports for the frontmost app
HUSH_HOME=/tmp/x .build/debug/HushMac --dump-menu    # print the menu contents
HUSH_HOME=/tmp/x .build/debug/HushMac --selftest     # drive the real hotkeys against TextEdit (see below)
HUSHMAC_ASSUME_UNTRUSTED=1 ...                       # behave as if Accessibility were not granted
HUSHMAC_HUSHD_ARGS="--keystore file --no-mdns"       # extra arguments when the app launches hushd
```

`--selftest` needs TextEdit frontmost with a document open and Accessibility granted to the terminal you run it from.
It posts the real hotkeys and keystrokes, types fake test credentials, reads TextEdit's text back through
Accessibility, and saves and restores your clipboard. Seed `hushd` first (a login whose title contains "github",
and a remote clip containing `https://example.com/pricing`); see the checks in `AppDelegate.selftest()`.

## Known gaps

- Hotkeys are not configurable in a UI, and there is no preferences window.
- The popup has a fixed height (six rows), so a short list leaves empty space.
- Clips are text, with image and file paste implemented in the app but untested until `hushd` produces those clips.
- The "paused" state of capture is tracked in the app only; `hushd` does not report it in `status`.
- Whether a clip is a secret (sent with `hush secret`) is not visible to the app: it shows as "Text, N B".
- Strings holding revealed passwords are Swift `String`s and cannot be reliably zeroed from memory.
- Caret placement depends on the target app exposing it through Accessibility; apps that do not (some terminals,
  custom-drawn editors) fall back to the focused element's frame, then to the mouse pointer.
