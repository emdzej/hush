# A tour of Hush

This is a walk through using Hush day to day, from the first device to recovering after losing everything. Each step shows the app, with the command-line equivalent folded underneath. For install steps, start with [Getting started](/guide/getting-started).

## 1. Start on your first device

Open Hush. The first time, its window shows the welcome screen: give the identity a name (yours, usually; your other devices see it when they join) and choose **Create identity**.

Hush then shows **24 recovery words, once**. Write them on paper; Hush does not save them to a file. They rebuild your identity if you ever lose every device; nobody else can recover it for you.

<div class="shots">
<figure><img src="/screens/mac-welcome.png" alt="Hush welcome screen on macOS" /><figcaption>The welcome screen on a Mac.</figcaption></figure>
<figure><img src="/screens/linux-welcome.png" alt="Hush welcome screen on Linux" /><figcaption>The same on Linux.</figcaption></figure>
</div>

<div class="shots phones">
<figure><img src="/screens/ios-first-run.png" alt="Hush welcome screen on iOS" /><figcaption>On iPhone: create an identity, or join a device you already have.</figcaption></figure>
</div>

::: details From the command line
```sh
hushd &
hush init --name "Alex"            # write the 24 words on paper
```
:::


## 2. Add a second device

On the new device choose **Join my other devices**. Nearby identities are listed by name with the device they were found on ("Alex, via MacBook Pro"); pick yours. Both devices then show the **same 6-digit code**: the new one while it waits, the other under **Devices**, where you **Approve** it.

<div class="shots phones">
<figure><img src="/screens/ios-join-code.png" alt="The join code shown on the new device while waiting" /><figcaption>The new device waits and shows its code.</figcaption></figure>
<figure><img src="/screens/ios-devices.png" alt="Devices list after approval" /><figcaption>The Devices tab after approval.</figcaption></figure>
</div>

<div class="shots">
<figure><img src="/screens/mac-window-devices.png" alt="Approving a join request on macOS" /><figcaption>Approve on a device you already have, only if the code matches.</figcaption></figure>
</div>

Approve only when the codes are identical, and confirm on the new device that they are. A different code means something is between the two devices, so deny it there and answer **No** on the new one. Devices on the same network find each other automatically; over a VPN such as Tailscale, type the other device's address (the **Devices** page lists this device's local and Tailscale addresses).

::: details From the command line
```text
$ hush join "MacBook Pro"             # or an address: hush join 100.64.0.7:4433
This device shows the code

    847 045

The other device shows a code too. Approve there only if it is this one.
Does the other device show 847 045? [yes/no] yes

$ hush pending                        # on the device you already trust
847 045  iPhone  (2e019019aa31f0c7)
$ hush approve "847 045"
```
:::


## 3. Copy here, paste there

Copy as usual. Within a moment your other devices list the item (the **Clips** page in the window), but the content stays where it is until you use it. From the command line:

```text
$ hush clips
28bc95c7  1s ago  iPad         example.com/pricing  [on demand]
e74fc97c  2s ago  MacBook Pro  Renew the domain by the 15th
cd96f9d3  2s ago  iPad         Screenshot.png (42 KB)  [on demand]
6f8a81d4  3s ago  Pixel 9      Meeting moved to Thursday  [device offline]
```

`[on demand]` means it will be fetched when you paste. `[device offline]` means the device holding it is switched off or unreachable; you can paste it once that device is back.

With the desktop app, a shortcut opens a picker right where you are typing:

<div class="shots">
<figure><img src="/screens/mac-clips.png" alt="Clips picker on macOS" /><figcaption>macOS: the picker opens under the caret. Cloud badges mark content fetched on paste.</figcaption></figure>
<figure><img src="/screens/win-clips.png" alt="Clips picker on Windows" /><figcaption>Windows: the same picker with Ctrl+Alt+Shift+V.</figcaption></figure>
</div>

On iPhone, add the **Hush Clips** keyboard in Settings > General > Keyboard > Keyboards, then switch to it with the globe key: your recent clips appear as chips, and tapping one types it. To send something from the phone, share it to **Hush** from any app's share sheet; it goes out as soon as the Hush app is open.

What to know:

- History lasts **24 hours** by default. Pin an item to keep it.
- Text, images and files work, up to 100 MB each. Save one with `hush paste --remote -o file`.
- `hush secret` sends something with no preview that disappears after 60 seconds. Type it at the prompt or pipe it in; it is never taken from the command line, where other programs and your shell history would see it.
- Anything a password manager marks as concealed is never recorded (on macOS, Windows and KDE). For anything else sensitive, switch on **Pause recording** in Settings (or `hush pause`) first.
- Another device's clip is never put on your clipboard unless you choose it.

<div class="shots phones">
<figure><img src="/screens/ios-clips.png" alt="Clips on iOS, with an inline image" /><figcaption>On iPhone, open an item to fetch it; images show inline.</figcaption></figure>
</div>

## 4. Passwords

Bring your passwords in once:

- **Apple Passwords** (macOS / iOS 26+): **Export Data to Another App** → Hush. The logins arrive directly; no file is ever written.
- **A CSV export** from Apple Passwords or another manager: **Import from Apple Passwords (CSV)…** on the Passwords page (or `hush vault import passwords.csv`), then delete the file: it holds every password in plain text.

Then use them without copying:

<div class="shots">
<figure><img src="/screens/mac-passwords.png" alt="Credentials picker on macOS" /><figcaption>Press the shortcut where you are signing in. Passwords stay masked.</figcaption></figure>
<figure><img src="/screens/win-passwords.png" alt="Credentials picker on Windows" /><figcaption>Windows: Enter types the password, Tab types the username first.</figcaption></figure>
</div>

- **Enter** types the password into the field. It is sent as key presses, so it never touches the clipboard.
- **Tab** types the username, a Tab, then the password.
- The list narrows to the site or app you are in; clear that filter to see everything. When the match comes only from the window's title, which any page can set, the first Enter just says so and the second types.
- Hush types only into the window the picker opened over. If another window comes to the front while it types, it stops.
- The digit keys pick clips; a password is never typed by a single key.
- **→** lists an entry's other fields, such as the two halves of an API key; **Enter** types the one you pick. See [Keys and other credentials](/guide/passwords#keys-and-other-credentials).
- To reveal or copy, use the reveal and copy keys. A copied password clears from the clipboard after 30 seconds.
- On iPhone, turn on Hush in Settings > General > AutoFill & Passwords: sign-in fields offer your Hush logins after Face ID.

<div class="shots phones">
<figure><img src="/screens/ios-passwords.png" alt="Password list on iOS" /><figcaption>The list on iPhone.</figcaption></figure>
<figure><img src="/screens/ios-password-detail.png" alt="Password detail with the password masked" /><figcaption>Detail: masked until you reveal it.</figcaption></figure>
<figure><img src="/screens/ios-passwords-dark.png" alt="Password list in dark mode" /><figcaption>Dark mode follows the system.</figcaption></figure>
</div>

## 5. Your devices

The **Devices** page lists every device in your identity and whether it is connected. **Settings → Identity** renames the identity; every device picks the new name up.

<div class="shots">
<figure><img src="/screens/mac-window-settings.png" alt="Settings on macOS with the identity name" /><figcaption>Settings on a Mac: the identity name, pausing, shortcuts.</figcaption></figure>
</div>

To retire a device you lost or sold, choose **Remove…** next to it. Your other devices stop trusting it and your passwords move to a new key it never receives. It erases its passwords and clips if it comes online again; one in someone else's hands may not, so after losing a device also change the passwords that mattered.

::: details From the command line
```text
$ hush devices
MacBook Pro          19d00a02a1b4c2e8  (this device)
iPad                 7c0e4b9a55d1f3a6
$ hush remove iPad
$ hush rename "Alex"
```
:::


## 6. Backup and recovery

Your computers write a backup of your passwords every day and keep the last seven. Only the 24 words open it, so it is safe on a shared drive or a USB stick. See [Backups](/guide/identity#backups) for where they go. You can also export a passphrase-encrypted file: **Export an encrypted backup…** on the Passwords page (or `hush vault export backup.hush`).

If you set up a new device with the 24 words while another of your devices is still around, it gets everything back from that device. If you lose **every** device, you need the 24 words and a backup. On a fresh install choose **I lost all my devices**, enter the words, then **Import a Hush backup…**.

::: details From the command line
```sh
hush restore                              # asks for the 24 words
hush restore-backup "Hush backup 2026-12-05 1430.hushbackup"
hush vault import-encrypted backup.hush   # a passphrase-encrypted export
```
:::

The words alone restore your identity, not your data, because no server keeps a copy.

## 7. If something does not work

| Symptom | What to try |
|---|---|
| The new device does not see the other one | Both must be on the same network. Over a VPN use `hush join <address>` and `hush peer add <address>`. Check that a firewall allows the Hush port. |
| The codes do not match | Deny the request and start again. |
| A clip says `[device offline]` | The device that copied it is off or unreachable. It can be pasted when it is back. |
| A shortcut does nothing on macOS | Grant Accessibility in System Settings, or the picker opens at the pointer and cannot paste. |
| Nothing is recorded | You may have paused capture: run `hush resume`. |

Next: [Apps](/guide/apps) for each platform's shortcuts and what has been verified, and [Security](/guide/security) for how it is protected.
