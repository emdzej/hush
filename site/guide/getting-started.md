# Getting started

Hush is an app on each of your devices. The app looks after a small background service (`hushd`) that does the syncing; you never have to start it yourself. Everything can also be done from the command line (`hush`), shown under each step.

There are no published downloads yet: build the app for your platform from the source. Release packages will come with an install script that sets everything up for your user, no administrator rights needed: `install.sh` on macOS and Linux, `install.ps1` on Windows. Each one also has `--uninstall` (`-Uninstall` on Windows), which keeps your data.

## 1. Install

| Platform | How | Notes |
|---|---|---|
| **macOS** 14+, Apple silicon | The Mac App Store, coming soon (the same purchase as iPhone and iPad); until then, build it: `apps/macos/build-app.sh` | Menu bar app with global shortcuts. Asks for Accessibility so it can type passwords. |
| **Windows** 10/11 | `cargo build --release -p hush-win -p hush-daemon -p hush-cli` | Tray app; see [Apps](/guide/apps). |
| **Linux** (GTK 4) | `cd apps/linux && cargo build --release` | X11 fully, Wayland with limits; see [Apps](/guide/apps). |
| **iPhone / iPad** | [The App Store](https://apps.apple.com/app/id6845405760) (one purchase, Mac included once it is out); or build `apps/ios`: `./build-rust.sh`, `xcodegen generate`, build in Xcode | Keyboard and AutoFill extensions, Share to Hush. |
| **Android** 8+ | Google Play, coming soon; until then `apps/android`: `./build-rust.sh`, then `./gradlew assembleDebug` | Autofill service and a clips keyboard. |
| **Command line** | `cargo build --release` | `hushd` and `hush` in `target/release/`, on any of the above. |

Start Hush once it is installed. On a desktop it lives in the menu bar or tray; the window opens by itself the first time.

What the install scripts set up, so you know what to remove by hand if you built from source:

- **Linux:** the programs in `~/.local/bin`, a systemd user service (`hush.service`) that runs `hushd` in your desktop session, a menu entry and an autostart entry.
- **macOS:** the app (from the Mac App Store once it is out, or built yourself) runs its own `hushd`; no script is needed. The `hush-cli-macos` package's `install.sh` is for the command line on its own: `hushd` and `hush` in `~/.local/share/hush-cli`, linked from `/usr/local/bin`, and a login agent that keeps `hushd` running.
- **Windows:** the programs in `%LOCALAPPDATA%\Programs\Hush`, added to your PATH, a Start menu shortcut, and start at sign-in (the same switch as in the app's Settings).

## 2. Your first device

Hush starts on the welcome screen. Give your identity a name (usually your own: other devices see it when they join), then **Create identity**.

<div class="shots">
<figure><img src="/screens/mac-welcome.png" alt="Welcome to Hush on macOS: name the identity, or join another device" /><figcaption>The welcome screen on a Mac.</figcaption></figure>
<figure><img src="/screens/mac-phrase.png" alt="The 24 recovery words" /><figcaption>Your 24 recovery words, shown once.</figcaption></figure>
</div>

Hush then shows **24 recovery words, once**. Write them on paper; Hush does not offer to save them to a file, because a file can be copied or synced without you noticing. They are the only way back if you ever lose every device; nobody can recover them for you. Tick the box to continue.

::: details From the command line
```sh
hushd &
hush init --name "Your name"          # write the 24 words on paper
```
:::

## 3. Add another device

On the new device choose **Join my other devices**. Identities nearby are listed by name, with the device they were found on underneath ("Alex, via MacBook Pro"). Pick yours, and the new device shows a **6-digit code**.

On a device you already have, the request appears under **Devices** with the same code (and as a notification). **Approve** only if the codes are identical; a different code means something is in between, so **Deny** it. Then, on the new device, answer **Yes, the same code**: it joins only after both sides have checked. A device posing as yours would show a different code, or no request would appear on yours at all.

<div class="shots">
<figure><img src="/screens/mac-window-devices.png" alt="Devices page on macOS with a join request, its code, and this Mac's addresses" /><figcaption>Approving a new device on a Mac.</figcaption></figure>
<figure><img src="/screens/linux-devices.png" alt="Devices page on Linux with a pending join request" /><figcaption>The same on Linux.</figcaption></figure>
</div>

On the same network devices find each other by themselves. Over a VPN such as Tailscale, type the other device's address instead: the **Devices** page shows this device's addresses (local network and Tailscale) to copy.

::: details From the command line
On the new device:
```sh
hush discover                 # identities and devices on the network
hush join "MacBook Pro"       # or an address: hush join 100.64.0.7:4433
                              # then answers: does the other device show the same code?
```
On a device you already trust:
```sh
hush pending                  # the same code and the device name
hush approve "123 456"
```
:::

## 4. Copy here, paste there

Copy as usual. Your other devices list the item at once, but the content stays where it is until you paste it there.

| Shortcut (macOS) | Windows / Linux | Does |
|---|---|---|
| ⌥⌘V | Ctrl+Alt+V | Paste the newest clip copied on another device |
| ⌥⇧⌘V | Ctrl+Alt+Shift+V | Open the clips picker at the cursor |
| ⌥⌘P | Ctrl+Alt+P | Open the credentials picker at the cursor |

The **Clips** page in the window lists everything from the last 24 hours, lets you pin a clip, and sends text or a file. On iPhone, share anything to **Hush** from the share sheet, or paste with the Hush keyboard. Use **Pause recording what I copy** in Settings before handling something sensitive; anything a password manager marks as concealed is never recorded.

<div class="shots">
<figure><img src="/screens/mac-window-clips.png" alt="Clips page on macOS" /><figcaption>Clips from every device, newest first.</figcaption></figure>
<figure><img src="/screens/ios-clips.png" alt="Clips on iPhone" /><figcaption>The same clips on iPhone.</figcaption></figure>
</div>

::: details From the command line
```sh
hush send "https://example.com"     # or pipe: echo hi | hush send
hush clips                          # recent clips from every device
hush paste --remote --copy          # newest clip from another device, onto this clipboard
hush secret                         # type it at the prompt (or pipe it in): no preview, gone after 60 seconds
hush send --file report.pdf         # images and other files too (up to 100 MB)
hush pause                          # stop recording local copies
```
:::

## 5. Passwords

Bring your passwords in once, from any device; they reach the others by themselves.

- **From Apple Passwords** (macOS / iOS 26+): in Passwords choose **Export Data to Another App** and pick Hush. Logins arrive directly, with no file on disk. (On the Mac this needs the new Xcode-built app; see [Apps](/guide/apps).)
- **From a CSV export** (Apple Passwords, or compatible): **Import from Apple Passwords (CSV)…** in the Passwords page's menu, then delete the file.

On iPhone (iOS 26.2+) and Android, Hush also offers to save a login when you sign in somewhere new or change a password; see [Saving as you type](/guide/passwords#saving-as-you-type).

Fill them with the credentials picker (⌥⌘P), which types the password into the field rather than putting it on the clipboard, or with AutoFill on iPhone (Settings → AutoFill & Passwords → Hush). The **Passwords** page adds, edits and generates passwords, and makes an encrypted backup (**Export an encrypted backup…**).

**One-time codes.** A login can hold its two-factor setup, so Hush shows the 6-digit code next to the password, counting down. When a site offers an authenticator app, edit the login and paste the `otpauth://` link or the setup key under **One-time code**. On a Mac, **Read QR code** reads the QR from a screenshot on the clipboard (⌃⇧⌘4). On iPhone, **Scan QR code** uses the camera. Codes imported from Apple Passwords come along by themselves. The setup syncs with the login, encrypted like the password; codes are worked out on each device and never go through clip history. ⌥⌘P then ⌘O types the code, and AutoFill offers it on code fields (macOS 15, iOS 18).

<div class="shots">
<figure><img src="/screens/mac-window-passwords.png" alt="Passwords page on macOS" /><figcaption>Passwords on a Mac.</figcaption></figure>
<figure><img src="/screens/ios-passwords.png" alt="Passwords on iPhone" /><figcaption>And on iPhone.</figcaption></figure>
</div>

::: details From the command line
```sh
hush vault import passwords.csv     # delete the file afterwards
hush vault list
hush vault get github -p            # print only the password
hush vault add "Example" --url https://example.com --user me
hush vault otp example              # paste the one-time-code setup (prompted)
hush vault code example             # the current code and seconds left
hush vault export backup.hush       # passphrase-encrypted
```
:::

**Wi-Fi networks** live in the same vault: add one with **Add Wi-Fi network**, show its QR code for a phone to join, or join it from the app. See [Wi-Fi networks](/guide/passwords#wi-fi-networks).

## 6. Removing a device, and recovery

Remove a lost device on the **Devices** page (or `hush remove tablet`). No device trusts it any more, and new passwords use a fresh key it never receives. It erases its passwords and clips if it comes online again, but one in someone else's hands may not, so change the passwords that mattered.

If you set up a new device with the 24 recovery words while your other devices are still around, they let it back in and give it everything. If you lose **every** device, you also need a backup. Hush writes one a day on your computers (see [Backups](/guide/identity#backups)), and only the 24 words open it.

::: details From the command line
```sh
hush restore                           # prompts for the 24 words; same identity as before
hush restore-backup "Hush backup 2026-12-05 1430.hushbackup"   # if no other device is left
```
:::

The words alone bring back your identity, not your data: there is no server holding a copy. See [A tour of Hush](/guide/tour) for a longer walk through, and [Apps](/guide/apps) for what each platform can do.
