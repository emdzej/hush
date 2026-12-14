# Apps

Hush is a native app per platform. Each one has a window to set up and manage everything (identity, clips, passwords, devices, settings) and, on desktops, global shortcuts and small pickers at the caret. The apps are thin: a background service (`hushd`), also usable from the command line, does the syncing and the cryptography.

## macOS

A menu-bar app (SwiftUI and AppKit) with a management window, global shortcuts and a picker that opens **at the text caret** of the app you are typing in.

<div class="shots">
<figure><img src="/screens/mac-window-passwords.png" alt="The Hush window on macOS, Passwords page" /><figcaption><b>The window.</b> Clips, Passwords, Devices and Settings; open it from the menu bar.</figcaption></figure>
<figure><img src="/screens/mac-window-passwords-dark.png" alt="The same page in dark mode" /><figcaption>It follows the system appearance.</figcaption></figure>
</div>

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

In a picker, ↑ ↓ move, ↵ chooses, esc closes, `1`–`9` pick a row, and typing searches. In the credentials picker ↵ types the password, ⇥ types the username, a Tab and then the password, ⌘U types only the username, ⌘O types the one-time code, ⌘R reveals the highlighted password for 10 seconds and ⌘C copies it (cleared after 30 seconds).

### How it behaves

- **It never takes focus.** The picker is a non-activating panel, so the app you were typing in stays frontmost and keeps its selection.
- **It opens where you are typing.** The caret position comes from the Accessibility API. Where an app does not expose it (some terminals and Electron apps), the picker falls back to the focused field, then the pointer.
- **Clips are pasted, passwords are typed.** A clip is placed on the pasteboard, pasted with ⌘V and the previous clipboard is restored. A password is sent as key events and is never on the pasteboard.
- **It stays out of screenshots.** The picker is excluded from screen capture.

### Install

**Coming soon to the Mac App Store**: the [App Store purchase](https://apps.apple.com/app/id6845405760) for iPhone and iPad will cover the Mac too. Until then, build it:

```sh
cd apps/macos && ./build-app.sh     # Xcode build: build/Hush.app with its extensions, hushd and hush
open build/Hush.app
```

Grant **Accessibility** in System Settings > Privacy & Security > Accessibility (on macOS 27: **Device Control and Data Access**). Without it the picker opens at the pointer, clips are left on the clipboard for you to paste, and passwords cannot be typed. Input Monitoring is not needed. The build needs Xcode, signed in to a development team (set in `apps/macos/project.yml`); `UNSIGNED=1 ./build-app.sh` makes an ad-hoc signed app without the extensions working.

**Signed and installed, not yet tried:** an **AutoFill provider** so Safari and other apps' password fields offer Hush logins (Touch ID or your password first), a **Share extension** (Share → Hush sends at once), and Hush as a destination for Apple Passwords' **Export Data to Another App**. macOS registers both extensions; turn on AutoFill in System Settings > General > AutoFill & Passwords.

**Wi-Fi and Bluetooth.** Wi-Fi networks have their own page in the window, with the QR code (on request). The app runs in the App Sandbox, so it does not join networks or read the ones the Mac knows: bring those in with Apple Passwords' export, or with `hush wifi import` from the command line. The app's `hushd` looks for your phone over Bluetooth when they share no network; macOS asks for Bluetooth access the first time. Saving passwords typed into Safari is not possible on macOS yet: Apple offers it to password managers on iOS only.

## iOS and iPadOS

A SwiftUI app with the Rust engine embedded, a keyboard extension for clips, an AutoFill provider for passwords and a Share extension. iOS has no global shortcuts and does not let apps watch the clipboard in the background, so on iOS you send with a button or the share sheet and paste with the Hush keyboard.

<a class="hush-badge" href="https://apps.apple.com/app/id6845405760"><img class="only-light" src="/badges/app-store-black-en.svg" alt="Download on the App Store" /><img class="only-dark" src="/badges/app-store-white-en.svg" alt="Download on the App Store" /></a>

<div class="shots phones">
<figure><img src="/screens/ios-first-run.png" alt="Hush welcome screen: create an identity or join a discovered device" /><figcaption>First run: create an identity or join a device found on the network.</figcaption></figure>
<figure><img src="/screens/ios-join-code.png" alt="The six-digit code shown while waiting for approval" /><figcaption>The same code appears on the device that approves you.</figcaption></figure>
<figure><img src="/screens/ios-clips.png" alt="Clips list with an inline image" /><figcaption>Clips from your other devices; content is fetched when you open it.</figcaption></figure>
<figure><img src="/screens/ios-password-detail.png" alt="A login with a masked password" /><figcaption>Passwords are masked; copies clear after 30 seconds.</figcaption></figure>
<figure><img src="/screens/ios-devices.png" alt="Device list showing a connected MacBook Pro" /><figcaption>Your devices and their connection state.</figcaption></figure>
</div>

**What has been verified:** the app builds and runs in the iOS Simulator, discovered a Mac by mDNS, joined it with matching codes after approval, synced passwords and fetched an image clip on demand over the encrypted connection. The database is encrypted and lives in the shared App Group container.

**The Hush keyboard works inside another app.** In the Simulator, with the keyboard added in Settings and chosen in Safari, the clips from the Mac appeared as chips and tapping one inserted exactly that text into a web page's text field. It works without "Allow Full Access", stays at about 28 MB (the limit on devices is around 48 MB) and opens no network connections: it only reads the shared database.

<div class="shots phones">
<figure><img src="/screens/ios-keyboard.png" alt="The Hush keyboard in Safari with recent clips as chips and the chosen text inserted" /><figcaption>The Hush keyboard in Safari: tap a chip to insert it. (The first line of each chip renders slightly blurred, a known cosmetic bug.)</figcaption></figure>
</div>

**AutoFill fills a login in Safari** (Simulator): Hush is listed under AutoFill & Passwords, offered on a password field, and fills the username and password after Face ID. The fix was putting the AutoFill entitlement on both the app and the extension.

**What has not been verified:** the suggestion bar above the keyboard (the Simulator refuses to register Hush's logins for it), the **Share extension** and the **import from Apple Passwords** (*Export Data to Another App*, iOS 26+): both are built, unit-tested and installed on a phone, but not yet tried there. The app itself runs on a real iPhone and finds a Mac on the network; there has been no run on iPad.

**Saving and suggesting passwords** (iOS 26.2+): with Hush as the AutoFill provider, iOS offers to save a login you type into a site or an app, and Hush can suggest a strong password on a sign-up form. The save is decided the same way as on Android (new, changed or the same password). Unit-tested; not yet tried in Safari on a phone.

**Wi-Fi and Bluetooth.** A Wi-Fi network shows its QR code and a **Join this network** button (iOS asks first); add one by scanning a router's code with the camera. While Hush is open, the iPhone can be reached over Bluetooth by your Mac or PC when they share no network. Neither has been tried on a real phone yet.

## Linux

A GTK4 app with a tray icon, global shortcuts and the same two pickers: clips and credentials. Passwords are typed into the field and never go through the clipboard.

<div class="shots">
<figure>
<img src="/screens/linux-passwords.png" alt="The Hush credentials picker on Linux, narrowed to one login by the window title chip" />
<figcaption>The credentials picker, narrowed by the title of the window in front. Captured by the automated test on a Linux machine in CI.</figcaption>
</figure>
</div>

**What has been verified**, automatically on GitHub Actions (Ubuntu, X11 with a window manager): a global shortcut opens the picker, Enter types the password into the focused field and focus returns to it, Tab types a username, Tab and the password across two fields, a digit in the clips picker pastes with Ctrl+V, the clipboard never held the password, and the popup appears at a requested position. The Secret Service key store passes its tests against KDE's wallet.

**Wi-Fi.** **Add > Wi-Fi network**, a QR code and **Join** (through NetworkManager), and **More > Import saved networks**. `hushd` looks for your phone over Bluetooth (BlueZ) when they share no network. A real join and the import are not verified: CI machines have no Wi-Fi.

**What has not:** typing and shortcuts through the Wayland portals compile but have never run, because they need a real session and your approval in a dialog. On Wayland the compositor does not reveal where the caret is, so the picker opens at the top centre of the screen. GNOME and KeePassXC are untested, the tray icon was not checked on screen, and the picker takes focus and gives it back instead of being non-activating as on macOS.

## Windows

A Rust and Slint app with a tray icon, global shortcuts (Ctrl+Alt+V pastes the newest remote clip, Ctrl+Alt+Shift+V opens the clips picker, Ctrl+Alt+P the credentials picker) and the same two pickers. The picker opens under the text caret without taking focus, passwords are typed and never go through the clipboard, and anything it copies is kept out of Windows clipboard history.

<div class="shots">
<figure>
<img src="/screens/win-clips.png" alt="The Hush clips picker on Windows" />
<figcaption>The clips picker on Windows, captured by the automated test on a Windows machine in CI.</figcaption>
</figure>
<figure>
<img src="/screens/win-passwords.png" alt="The Hush credentials picker on Windows with masked passwords" />
<figcaption>The credentials picker. Enter types the password, Tab types username then password.</figcaption>
</figure>
</div>

**What has been verified**, on a real Windows machine in GitHub Actions (Windows Server 2025, with Notepad as the target): all three shortcuts register, the picker opens exactly below the caret and never takes focus, choosing a clip pastes it and restores your clipboard, Enter types a password without it touching the clipboard, Tab types username, Tab and password, a password you copy is flagged for clipboard history to skip and is cleared after the timeout, and text, image and file clips go out in the right formats. 56 checks pass. The same test found a real bug along the way: copied passwords were not being cleared, now fixed.

**Wi-Fi.** The Passwords page has **Add Wi-Fi network** (with its QR code and Join) and **Import saved Wi-Fi**, which reads the networks Windows knows. `hushd` looks for your phone over Bluetooth when they share no network.

**What has not:** browsers, Electron apps, terminals and elevated windows as targets; display scaling other than 100% and multiple monitors; AltGr layouts and input methods; clicking tray menu items; pasting an image or file into a real app; Windows 10 and ARM; and code signing.

## Android

A Kotlin and Jetpack Compose app (Material 3, with your wallpaper's colours) on the same engine, with the same four tabs as on iPhone, an **Autofill service** and a **clips keyboard**. Android lets an app read the clipboard only while it is in front, so you send a clip with the send button in Clips; there is no background capture.

**Coming soon to Google Play.** Until then, build it from `apps/android`.

<div class="shots phones">
<figure><img src="/screens/android-clips.png" alt="Clips on Android" /><figcaption>Clips from your other devices; an image is fetched when you open it.</figcaption></figure>
<figure><img src="/screens/android-wifi.png" alt="A Wi-Fi network with its QR code" /><figcaption>A Wi-Fi network, its QR code and Join.</figcaption></figure>
<figure><img src="/screens/android-save.png" alt="The system sheet offering to save a login to Hush" /><figcaption>Android offers to save a login you typed.</figcaption></figure>
</div>

**What has been verified**, in GitHub Actions on an Android 14 emulator against a real `hushd`: joining with matching codes, text and image clips (fetched on demand) and copying them, the synced passwords (masked, revealed, copied and cleared after 30 seconds), adding a login with a one-time code and a Wi-Fi network that both reach the computer, the Wi-Fi QR code read back by an image reader, the Autofill picker answering a real form, the system's **Save to Hush** sheet after a form is sent, renaming the identity, dark mode and Polish. The database key is wrapped by the Android Keystore.

**What has not:** the system's Autofill dropdown (it never appears on the CI emulator), saving from a real browser or app, the keyboard, the lock-screen check before a reveal, restoring from the 24 words, Bluetooth (opt-in in Settings; the emulator has none), and any real phone. The full table is in `apps/android/README.md`.
