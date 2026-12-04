# Getting started

Hush currently ships as a background service (`hushd`) and a command line (`hush`). The apps and global hotkeys come next.

## Build

```sh
git clone https://github.com/emdzej/hush && cd hush
cargo build --release
```

This produces `hushd` and `hush` in `target/release/`.

## First device

```sh
hushd &
hush init --name "Your name"
```

`hush init` prints a 24-word recovery phrase **once**. Write it down, or save it with `hush init --save <file>`; nobody can recover your data without it.

## Add a second device

On the new device:

```sh
hushd &
hush discover          # lists Hush devices on the network
hush join laptop       # prints a 6-digit code
```

On a device you already trust:

```sh
hush pending           # shows the same code and the device name
hush approve "123 456"
```

Approve only if the codes are identical on both screens. If you are not on the same network (for example over Tailscale), use an address: `hush join 100.64.0.7:4433`, and `hush peer add <address>` on the other side.

## Clipboard

```sh
hush send "https://example.com"     # or pipe: echo hi | hush send
hush clips                          # recent clips from every device
hush paste --remote                 # newest clip from another device
hush paste --remote --copy          # ...and put it on this clipboard
hush secret "tok_abc123"            # no preview, gone after 60 seconds
hush send --file report.pdf         # images and other files work too (up to 100 MB)
hush paste --remote -o report.pdf   # save a file or image instead of printing it
hush pause                          # stop recording local copies
```

Copies on this device are recorded and announced automatically. Content is only transferred when you paste it.

## Passwords

```sh
hush vault import passwords.csv     # Apple Passwords export; delete the file afterwards
hush vault list
hush vault get github -p            # print only the password
hush vault add "Example" --url https://example.com --user me
hush vault export backup.hush       # passphrase-encrypted
```

## Removing a device, and recovery

```sh
hush remove tablet        # name or key prefix, from `hush devices`
```

The device is no longer trusted by any of your devices and new passwords use a fresh key it never receives. It keeps whatever it had already synced, so remove a lost device and change the passwords that mattered.

If you lose **every** device, you need two things: the 24-word recovery phrase and a backup made with `hush vault export`.

```sh
hush restore                           # prompts for the 24 words; same identity as before
hush vault import-encrypted backup.hush
```

The phrase alone restores your identity, not your data, because there is no server holding a copy.

## Apps

On macOS there is a menu-bar app with global shortcuts and pickers at the caret; see [Apps](/guide/apps). Everything above also works from the command line on macOS, Linux and Windows.
