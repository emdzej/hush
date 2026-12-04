# A tour of Hush

This is a walk through using Hush day to day, from the first device to recovering after losing everything. Each step shows what you see and what to type. For install steps, start with [Getting started](/guide/getting-started).

## 1. Start on your first device

Run the background service and create your identity:

```sh
hushd &
hush init
```

`hush init` prints **24 recovery words, once**. Write them on paper, or add `--save <file>` to also write them to a new owner-only file (the apps have a Save to file button on the same screen). They rebuild your identity if you ever lose every device; nobody else can recover it for you. On a phone, the same choice is on the welcome screen:

<div class="shots phones">
<figure><img src="/screens/ios-first-run.png" alt="Hush welcome screen on iOS" /><figcaption>On iPhone: create an identity, or join a device you already have.</figcaption></figure>
</div>

## 2. Add a second device

On the new device, ask to join. Both devices then show the **same 6-digit code**:

```text
$ hush join laptop
Check that the other device shows this code, then approve it there:

    847 045
```

On a device you already trust:

```text
$ hush pending
847 045  iPhone  (2e019019aa31f0c7)
  approve only if this exact code is shown on that device: hush approve "847 045"

$ hush approve "847 045"
approved
```

<div class="shots phones">
<figure><img src="/screens/ios-join-code.png" alt="The join code shown on the new device while waiting" /><figcaption>The new device waits and shows its code.</figcaption></figure>
<figure><img src="/screens/ios-devices.png" alt="Devices list after approval" /><figcaption>After approval both devices show as connected.</figcaption></figure>
</div>

Approve only when the codes are identical. A different code means something is between the two devices, so deny it. Devices on the same network find each other automatically; over a VPN such as Tailscale, join by address (`hush join 100.64.0.7:4433`) and add the other side with `hush peer add`.

## 3. Copy here, paste there

Copy as usual. Within a moment your other devices list the item, but the content stays where it is until you use it:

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

On iPhone, add the **Hush Clips** keyboard in Settings > General > Keyboard > Keyboards, then switch to it with the globe key: your recent clips appear as chips, and tapping one types it. Passwords on iPhone can be copied from the app; the AutoFill integration for other apps is built but not yet verified (see [Apps](/guide/apps)).

What to know:

- History lasts **24 hours** by default. Pin an item (`hush pin <id>`) to keep it.
- Text, images and files work, up to 100 MB each. Save one with `hush paste --remote -o file`.
- `hush secret "tok_abc"` sends something with no preview that disappears after 60 seconds.
- On macOS, anything a password manager marks as concealed is never recorded. Elsewhere, run `hush pause` before handling sensitive data and `hush resume` afterwards.
- Another device's clip is never put on your clipboard unless you choose it.

<div class="shots phones">
<figure><img src="/screens/ios-clips.png" alt="Clips on iOS, with an inline image" /><figcaption>On iPhone, open an item to fetch it; images show inline.</figcaption></figure>
</div>

## 4. Passwords

Bring your passwords in once from an Apple Passwords export (or another manager's CSV):

```sh
hush vault import passwords.csv
rm passwords.csv        # the file holds every password in plain text
```

Then use them without copying:

<div class="shots">
<figure><img src="/screens/mac-passwords.png" alt="Credentials picker on macOS" /><figcaption>Press the shortcut where you are signing in. Passwords stay masked.</figcaption></figure>
<figure><img src="/screens/win-passwords.png" alt="Credentials picker on Windows" /><figcaption>Windows: Enter types the password, Tab types the username first.</figcaption></figure>
</div>

- **Enter** types the password into the field. It is sent as key presses, so it never touches the clipboard.
- **Tab** types the username, a Tab, then the password.
- The list narrows to the site or app you are in; clear that filter to see everything.
- To reveal or copy, use the reveal and copy keys. A copied password clears from the clipboard after 30 seconds.

<div class="shots phones">
<figure><img src="/screens/ios-passwords.png" alt="Password list on iOS" /><figcaption>The list on iPhone.</figcaption></figure>
<figure><img src="/screens/ios-password-detail.png" alt="Password detail with the password masked" /><figcaption>Detail: masked until you reveal it.</figcaption></figure>
<figure><img src="/screens/ios-passwords-dark.png" alt="Password list in dark mode" /><figcaption>Dark mode follows the system.</figcaption></figure>
</div>

## 5. Your devices

```text
$ hush devices
MacBook Pro          19d00a02a1b4c2e8  (this device)
iPad                 7c0e4b9a55d1f3a6
```

To retire a device you lost or sold:

```sh
hush remove iPad
```

Your other devices stop trusting it and your passwords move to a new key it never receives. It keeps whatever it had already synced, so after losing a device also change the passwords that mattered.

## 6. Backup and recovery

A backup is a passphrase-encrypted file. Make one now and then:

```sh
hush vault export backup.hush
```

If you lose **every** device, you need the 24 words and a backup:

```sh
hush restore                              # asks for the 24 words
hush vault import-encrypted backup.hush
```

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
