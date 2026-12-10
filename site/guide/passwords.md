# Passwords

A long-term vault, encrypted and replicated to every device in your identity. It holds **logins** (title, URL, username, password, notes and an optional one-time-code setup), **keys and other credentials** made of fields you label yourself, and **Wi-Fi networks**.

- On a desktop, a shortcut opens the **credentials picker**, filtered by the app or site you are in. Passwords are typed into the field, so they never pass through the clipboard.
- On iPhone and Android, Hush fills logins through the system's AutoFill.
- A login belongs to a site when both are on the same registrable domain (by the Public Suffix List, so `accounts.example.com` matches `example.com` but `a.github.io` does not match `b.github.io`). When nothing matches, AutoFill lists nothing and offers **Show All Logins**, so a look-alike site gets no suggestion. On Android a web address counts only from a known browser; other apps match logins saved for that app.
- Passwords you copy on purpose are kept out of clipboard history and cleared after 30 seconds.

## Saving as you type

When you sign in or sign up somewhere with a password Hush doesn't know, Hush offers to save it, as the system password manager would:

- **New login:** it is saved, with the site or the app it came from.
- **Changed password** for a login Hush already has: the password is updated in place; the title, notes and one-time code stay.
- **Same password:** nothing happens.

| Platform | How |
|---|---|
| **iPhone / iPad** (iOS 26.2+) | Hush is your AutoFill provider (Settings → General → AutoFill & Passwords). The system asks whether to save to Hush, and Hush can also suggest a strong password on a sign-up form. |
| **Android** | Hush is your Autofill service (in Android's settings, under passwords and Autofill). After a login form is sent, Android shows "Save username and password to Hush?". |
| **macOS, Windows, Linux** | Not yet. Desktop systems don't let a password manager see what you type into a browser; that needs a browser extension, which is not built yet. Add the login in Hush instead. |

## Keys and other credentials

Not everything is a username and a password. An S3 access key is an access key ID and a secret access key; a server might have a root password and a recovery code. Any entry can hold extra **fields**, each with a label you choose, its value, and whether it is **secret**.

- **Add** offers a kind: **Login**, **API key** (with *Access key ID* and *Secret access key* ready to fill) or **Other** (fields only). A key or other credential needs no username or password.
- A secret field is masked, and is revealed or copied like a password: copies clear after 30 seconds, and on a phone it asks for Face ID or the screen lock first. Other fields are shown as they are.
- In the desktop picker, **→** on an entry with fields lists what it can type (username, password and each field, by label); **Enter** types the one you choose and **Ctrl+C** (**⌘C** on a Mac) copies it. An entry without a password opens that list on Enter. Values are fetched only when you choose one.
- From the command line: `hush vault add "AWS (Alex)" --field "Access key ID=AKIA…" --secret-field "Secret access key"` (secret values are asked for, never taken from the command line), `hush vault get "AWS (Alex)" --field "Secret access key"`, and `hush vault field QUERY LABEL [--secret] [--rm]` to set or remove one.

Fields sync with the entry, encrypted like the password. An app from before fields existed keeps them when you edit the entry there.

## One-time codes

A login can carry its two-factor setup, so Hush shows the 6-digit code next to the password, counting down. Paste the `otpauth://` link or the setup key when you edit the login, or read the QR code (a screenshot on the clipboard on a Mac, the camera on iPhone). Codes from Apple Passwords come along on import. The setup syncs with the login, encrypted like the password; the codes themselves are worked out on each device.

## Wi-Fi networks

Keep your Wi-Fi networks next to your logins: name, password, security (WPA/WPA2/WPA3, WEP or open) and whether the network is hidden.

- **Share it as a QR code.** **Show QR code** brings up the code when you ask for it; point a phone's camera at it to join. While it is up the window is kept out of screenshots. This is the standard `WIFI:` code that iPhone and Android cameras read.
- **Join it.** The Windows and Linux apps connect directly; iPhone and Android ask the system first. The Mac app runs in the App Sandbox and cannot join networks; `hush wifi join` can.
- **Bring them in.** Read a router's QR code (the camera on iPhone, a screenshot on the clipboard on a Mac), or import the networks a computer already knows: **Import saved Wi-Fi** on Windows, **Import saved networks** on Linux, and on a Mac Apple Passwords' export (or `hush wifi import`, where the system asks for your password for each network it hands over).

Wi-Fi networks are never offered for filling login forms.

::: details From the command line
```sh
hush wifi add "Home" --security wpa     # the password is prompted for
hush wifi list
hush wifi qr "Home"                     # draws the code in the terminal
hush wifi join "Home"
hush wifi import                        # the networks this computer knows (on macOS: hush wifi import "Home")
```
:::

## Import and export

Import from Apple Passwords: on iOS 26+ and macOS with **Export Data to Another App** (no file on disk), or from its CSV export, which you should delete afterwards. **Export an encrypted backup…** writes a passphrase-encrypted file; together with your 24 recovery words it is how you come back if you lose every device.
