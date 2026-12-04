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

A SwiftUI app with the Rust engine embedded, a keyboard extension for clips and an AutoFill provider for passwords. iOS has no global shortcuts and does not let apps watch the clipboard in the background, so on iOS you send with a button and paste with the Hush keyboard.

<div class="shots phones">
<figure><img src="/screens/ios-first-run.png" alt="Hush welcome screen: create an identity or join a discovered device" /><figcaption>First run: create an identity or join a device found on the network.</figcaption></figure>
<figure><img src="/screens/ios-join-code.png" alt="The six-digit code shown while waiting for approval" /><figcaption>The same code appears on the device that approves you.</figcaption></figure>
<figure><img src="/screens/ios-clips.png" alt="Clips list with an inline image" /><figcaption>Clips from your other devices; content is fetched when you open it.</figcaption></figure>
<figure><img src="/screens/ios-password-detail.png" alt="A login with a masked password" /><figcaption>Passwords are masked; copies clear after 30 seconds.</figcaption></figure>
<figure><img src="/screens/ios-devices.png" alt="Device list showing a connected MacBook Pro" /><figcaption>Your devices and their connection state.</figcaption></figure>
</div>

**What has been verified:** the app builds and runs in the iOS Simulator, discovered a Mac by mDNS, joined it with matching codes after approval, synced passwords and fetched an image clip on demand over the encrypted connection. The database is encrypted and lives in the shared App Group container.

**What has not:** the keyboard and AutoFill extensions are built and embedded, but have only been exercised through their read path, not enabled and used inside other apps. Taps such as copy, add, import and export are written but were driven in the simulator with debug launch arguments rather than by hand. There has been no run on a real device or on iPad. Sharing the vault with the extensions needs a development team in Xcode.

## Windows, Linux and Android

Windows and Linux run the engine and the command line today (tested in CI). The native apps are in progress on the Linux side; the Windows and Android apps have not been started. Linux on Wayland will be a degraded tier: the compositor does not tell applications where the caret is.
