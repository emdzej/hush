# Hush for Linux

A tray app (GTK4, no web technology) that puts Hush's clipboard and passwords under global shortcuts,
with a picker that opens at the text caret where the desktop allows it. It is a thin client: `hushd`
does the syncing and cryptography and the app talks to it over the local control socket
(`$HUSH_HOME/hushd.sock`, default `~/.local/share/hush/hushd.sock`). If `hushd` is not running the app
starts the one next to it or on `PATH`.

**Status: first version. Read "What is verified" before relying on anything.**

## Shortcuts and pickers

| Keys | Action |
|---|---|
| Ctrl+Alt+V | Paste the newest clip copied on another device |
| Ctrl+Alt+Shift+V | Clips picker |
| Ctrl+Alt+P | Credentials picker |

Registered through the XDG GlobalShortcuts portal (KDE, GNOME 48+); you can rebind them in system
settings. On an X11 session without the portal the app grabs those keys on the root window. Anywhere
else, bind `hush-gtk --cmd paste|clips|passwords` to keys in your desktop settings.

In a picker: ↑ ↓ move, ↵ chooses, esc closes, `1`–`9` pick a row while the search is empty (Ctrl+1–9 always).
Clips: Ctrl+P pins. Credentials: ↵ types the password, ⇥ types username, Tab, password, Ctrl+U the username
only, Ctrl+R reveals the password for 10 s, Ctrl+C copies it (cleared after 30 s if unchanged), ⌫ on an empty
search drops the context chip (window title or app name that narrowed the list).

## The management window

Open it from the tray ("Open Hush…"), the app menu, or `hush-gtk --cmd manage`. It opens by itself on first run. It uses stock GTK
widgets and the system theme (light or dark follows your desktop); there are no custom colours.

* **First run:** create an identity (the 24 recovery words are shown once in a numbered grid, with no copy button, a required
  "I wrote it down" box and **Save to file…**, which writes "Hush recovery phrase.txt" with mode 0600), join a device found on the
  network or by address (the 6-digit code is shown large with the approve-only-if-it-matches warning; denial or timeout is reported),
  or restore from the 24 words.
* **Clips:** search, badges (on demand / offline / pinned), copy (fetches first), pin, send text, send a file.
* **Passwords:** search, add, edit, delete, reveal with the peek icon, copy with a 30 s clear, import an Apple Passwords CSV (with the
  delete-it reminder), encrypted export and import.
* **Devices:** this device and others (connected / offline), remove with confirmation, and pending join requests with their code and
  Approve / Deny. A desktop notification announces a new request.
* **Settings:** pause, shortcuts, start at login (an XDG autostart entry, started with `--background`).

### Identity name, icons, watermark

* The create screen asks for an **identity name** (required, prefilled from your account's real name); discovered devices are listed by
  identity name in bold with "via <device>" beneath; restore has an optional name; **Settings → Identity** shows the name and renames it.
* The app icon and tray mark are drawn by `data/gen-icons.py` from `scripts/icon.py`. `data/icons/hicolor` is meant to be installed
  under `~/.local/share/icons` (or `/usr/share/icons`) so the window and the tray can use `app.hush.linux` and the symbolic
  `app.hush.linux-symbolic`; until it is installed the tray falls back to an embedded grey pixmap. The faint mesh watermark is drawn behind
  the window, bleeding off the bottom-right corner.

### What CI verified for the window (Xvfb, `tests/ci-ui.sh`, run 47368812110)

Three real hushd instances plus the app. `hush-gtk --uitest` calls the widgets' handlers in-process (it sets text and emits clicks; it
injects no input events) and checks what the window and the daemons then do. The driver refuses to run outside CI.

| Flow | Result in CI |
|---|---|
| First run on a fresh device, create identity, 24 numbered words, Continue disabled until the box is ticked, words gone from the widget tree afterwards | verified (light and dark) |
| The saved phrase file: agreed content and mode 0600 (the code behind the button, not the file dialog) | verified |
| The recovery words never appear together in the app or daemon logs | verified |
| Join: the window shows a code, the script compares it with `hush pending` on the other device and approves, the window moves to the main view | verified |
| Synced clip listed with the "on demand" badge; synced password listed; the entry dialog shows the decrypted password | verified |
| Add a password in the window; it reaches the other device | verified |
| A third device asks to join; the request and its code appear under Devices, the code matches, Approve admits it | verified |
| Create is disabled until an identity name is entered; the name reaches the daemon; Settings shows the name that came with a join, and Rename reaches the daemon | verified in the next CI run (see below) |
| Pause reaches the daemon; start-at-login writes and removes the autostart entry | verified |

Screenshots of every step were read. **Not verified:** the file chooser dialogs (Save to file…, import, export, send file), the
confirmation dialogs (remove device, delete password), the restore-from-words flow in the window, the discovered-device rows with identity names (mDNS is off in CI), icon installation and how the tray icon looks on a real panel, the tray's notification for a new
request, Copy (clipboard) in the window, Wayland, and libadwaita-styled desktops other than the plain GTK theme used on the runner.

## Behaviour

- Clips are pasted by putting the content on the clipboard (flagged so clipboard managers skip it), sending
  Ctrl+V, and putting the previous text back after ~300 ms.
- Passwords are **typed as key events** and never put on the clipboard. The password is requested from
  `hushd` when you choose it, not when the list is shown. Clipboard copy is an explicit fallback (Ctrl+C).
- Key injection: XTest on X11; the RemoteDesktop portal (libei underneath) on Wayland.
- The caret position comes from AT-SPI. If it is not available the popup goes under the pointer (X11) or
  to the top centre of the screen (Wayland).
- Popup placement on Wayland uses wlr-layer-shell where the compositor has it (KDE, Sway, Hyprland; not GNOME).
  Elsewhere it is a plain window.

## What is not like macOS

- **Not non-activating.** The macOS panel never takes focus. A Linux picker must receive keystrokes, so it takes
  focus and the previous window gets it back when the picker closes (with layer-shell: keyboard mode
  Exclusive). Selections in the target field survive this in the tested case (below).
- **Not excluded from screen capture.** There is no portable way to do that on Linux.
- No lock shortcut yet (hushd has no lock command), no settings window, no key rebinding UI of our own.
- Wayland is the degraded tier from BRIEF.md: native Wayland clients cannot know where their window or the
  caret is on screen, so caret placement is X11 (and XWayland) only.

## What is verified

CI job `linux-app` (`.github/workflows/linux-app.yml`): Ubuntu 24.04, Xvfb + openbox, GTK on the **X11
backend**, a throwaway `hushd`, real synthetic key events through XTest. The self-test (`--selftest`,
`tests/ci-selftest.sh`) checks, and the artifact `linux-selftest` has screenshots:

| Verified in CI (X11 only) | |
|---|---|
| Ctrl+Alt+P through the X11 key grab opens the credentials picker | yes |
| The context chip narrows the list from the window title | yes |
| Enter types the password into the focused field; picker closes; the target window is active again | yes |
| Tab types username, Tab, password across two fields | yes |
| Clips picker: a digit pastes the clip with Ctrl+V into the focused text view | yes |
| The clipboard does not hold the password after typing (only counted when typing worked) | yes |
| AT-SPI: window title and an element rectangle for the focused widget | yes |
| Popup placed at a given anchor on X11 | yes |

Verified on the author's real KDE Plasma Wayland session, **without any input injection**: both pickers render
as a layer-shell surface at the requested position (screenshots read by eye).

## What only compiles (not verified anywhere)

| Not verified | Why |
|---|---|
| Typing and Ctrl+V through the **RemoteDesktop portal** (every Wayland session) | Needs a real Wayland session and the user approving the compositor's keyboard-control dialog |
| **GlobalShortcuts portal** registration and activation | Same: real session, binding dialog |
| **Caret placement on native Wayland** | AT-SPI screen coordinates are not meaningful there; the app deliberately ignores them (`HUSH_TRUST_ATSPI_COORDS=1` overrides) |
| A real caret rectangle | CI only got an element rectangle: GTK4 reports window-relative coordinates here. Other toolkits (Qt, Firefox, GTK3) are untested |
| **GDK clipboard set from an unfocused app on Wayland** | Untested. A `wl-copy` / `xclip` path is not implemented |
| **GNOME** (no layer-shell, no caret, portal behaviour) | Untested |
| Tray icon | Registers over StatusNotifierItem; no host in CI, so not observed |
| AutoStart, packaging | Not done |

## Build

```sh
sudo apt install libgtk-4-dev libatspi2.0-dev libx11-dev libxtst-dev      # Debian/Ubuntu
cargo build --release            # with layer-shell: needs libgtk4-layer-shell (Ubuntu 25.04+, Arch, Fedora)
cargo build --no-default-features   # without layer-shell
cargo test --no-default-features
```

`hush-gtk --show clips|passwords [--anchor X,Y] [--context TEXT] [--snapshot FILE] [--hold SECONDS]` shows a
picker for development. **`--selftest` injects real key events; run it only in a disposable CI container
(`tests/ci-selftest.sh` refuses to run without `CI=1`), never on a desktop.**

Environment: `HUSHGTK_HUSHD_ARGS` (extra arguments when the app launches hushd), `HUSH_SHORTCUTS=x11grab`
(skip the portal), `HUSH_TRUST_ATSPI_COORDS=1`.
