# Apps

Hush is a background service (`hushd`) with a command line, plus a native app per platform that adds global shortcuts and small pickers. The apps are thin: the service does the syncing and the cryptography.

## macOS

A menu-bar app (SwiftUI and AppKit) with global shortcuts and a picker that opens **at the text caret** of the app you are typing in.

<div class="shots">
<figure>
<img src="/screens/mac-clips.png" alt="The Hush clips picker listing a link, a note, an image, a PDF and a clip from an offline device" />
<figcaption><b>Clips picker.</b> Recent copies from every device. Cloud badges mean the content is fetched when you paste; a dimmed row means the device that holds it is offline.</figcaption>
</figure>
<figure>
<img src="/screens/mac-passwords.png" alt="The Hush credentials picker listing six logins with masked passwords" />
<figcaption><b>Credentials picker.</b> Passwords stay masked. Choosing a login types it into the field; it never passes through the clipboard.</figcaption>
</figure>
</div>

| Keys | Action |
|---|---|
| ⌥⌘V | Paste the newest clip copied on another device |
| ⌥⇧⌘V | Open the clips picker (last 24 hours, search, ⌘P pins) |
| ⌥⌘P | Open the credentials picker |

In a picker, ↑ ↓ move, ↵ chooses, esc closes, `1`–`9` pick a row, and typing searches. In the credentials picker ↵ types the password, ⇥ types the username, a Tab and then the password, ⌘U types only the username, ⌘R reveals the highlighted password for 10 seconds and ⌘C copies it (cleared after 30 seconds).

### How it behaves

- **It never takes focus.** The picker is a non-activating panel, so the app you were typing in stays frontmost and keeps its selection.
- **It opens where you are typing.** The caret position comes from the Accessibility API. Where an app does not expose it (some terminals and Electron apps), the picker falls back to the focused field, then the pointer.
- **Clips are pasted, passwords are typed.** A clip is placed on the pasteboard, pasted with ⌘V and the previous clipboard is restored. A password is sent as key events and is never on the pasteboard.
- **It stays out of screenshots.** The picker is excluded from screen capture.

### Install

```sh
cargo build --release
cd apps/macos && ./build-app.sh     # builds build/Hush.app with hushd and hush inside
open build/Hush.app
```

Grant **Accessibility** in System Settings > Privacy & Security. Without it the picker opens at the pointer, clips are left on the clipboard for you to paste, and passwords cannot be typed. Input Monitoring is not needed. The build is ad-hoc signed, which is enough to run it on your own Mac.

## iOS and iPadOS

The app, a keyboard extension for clips and an AutoFill provider for passwords are written and share the Rust engine through a generated Swift interface. They have **not been built or run yet**. iOS has no global shortcuts, so the keyboard and AutoFill provider are the integration points.

## Windows, Linux and Android

Windows and Linux run the engine and the command line today (tested in CI). The native apps are in progress on the Linux side; the Windows and Android apps have not been started. Linux on Wayland will be a degraded tier: the compositor does not tell applications where the caret is.
