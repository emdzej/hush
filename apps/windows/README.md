# Hush for Windows

A tray app (Rust + [Slint](https://slint.dev), no web technology) that puts Hush's clipboard and passwords
under global hotkeys, with a small picker that opens **at the text caret** of the app you are typing in.

It is a thin client: `hushd` (the Rust daemon) does the syncing and the cryptography, and the app talks to it over
the local control channel (a named pipe, `\\.\pipe\hush-<hash of the data directory>`). If `hushd` is not
running, the app starts the one next to it (or on `PATH`).

## The Hush window

Everything can be done from the app, without a terminal. The window opens by itself on first run, from the tray
(**Open Hush**, or **Review join requests…** when one is waiting), or with `hush-win --window`; `--background` starts
in the tray only (what "Start Hush when I sign in" registers). It uses the default Windows look: Slint's Fluent
style with the platform palette, so light and dark follow the system, with standard controls. The brand appears only
as the app icon and as an accent on join codes and the badge on Devices.

**First run** (shown while the device has no identity):

- **Create identity.** Explains the recovery words, then shows the **24 numbered words**. The words appear in a window
  that is excluded from screen capture and recording (`WDA_EXCLUDEFROMCAPTURE`) for as long as they are on screen.
  They are shown **once**; there is no way back from that screen. **Save to file…** (native save dialog, default name
  `Hush recovery phrase.txt`) writes a plain text file: a title, one warning line (*Anyone with these words can
  rebuild your identity. Keep this file offline.*) and the 24 numbered words. **Continue** stays disabled until the
  user ticks "I wrote all 24 words down, or saved them somewhere safe". The words are not kept by the window afterwards.
- **Join my other devices.** Devices found on the network (mDNS, refreshed every 2 s; only devices that already have
  an identity are offered) plus an address field for another network or a VPN. It then shows the **6-digit code** in
  large type with the instruction to approve only if the other device shows exactly that code, and watches for the
  result. A denied or unanswered request is reported with *Try again*.
- **I lost all my devices.** Enter the 24 words (spaces, line breaks, commas and `1.` numbering are tolerated); the
  words are checked against the word list and checksum as you type, with specific feedback (which position is not a
  recovery word, how many are missing). Restoring brings back the identity, **not the passwords**; the next step is
  importing a backup.

**Main window:**

- **Clips**: search; badges (text, image, file); *on demand* and *device offline* states; **Send clipboard**, **Send file…**;
  pin; **Copy** fetches the clip and puts it on the clipboard marked for exclusion from Win+V history and cloud sync.
- **Passwords**: list and search; details with the password masked, **Reveal** (hides itself after 10 s), **Copy**
  (cleared from the clipboard after 30 s, marked for exclusion from history); **Add login**, **Edit**, **Delete**
  (asks first); **Import CSV…** (reminds the user to delete the plain-text file); **Export backup…** (passphrase typed
  twice, at least 8 characters, encrypted by the daemon); **Import backup…** (wrong passphrase is refused with a reason).
- **Devices**: this device and the others, connected or offline; **join requests** with name, code and
  Approve / Deny; **Remove** asks first and says what removal does and does not do (the removed device keeps what it
  already had). A request that arrives while another page is open raises a notice in the window; the tray icon gets a
  dot and its tooltip says how many devices are waiting. There is no Windows toast notification.
- **Settings**: pause / resume recording copies, **Start Hush when I sign in** (per-user `Run` registry key), the
  shortcuts (fixed in this version) and the version.

## Hotkeys

| Keys | Action |
|---|---|
| Ctrl+Alt+V | Paste the newest clip copied on another device |
| Ctrl+Alt+Shift+V | Open the clips picker (last 24 h, search, Ctrl+P pins). Press again to close |
| Ctrl+Alt+P | Open the credentials picker |

In a picker: Up/Down move, Enter chooses, Esc closes, `1`-`9` pick a row directly while the search is empty
(Ctrl+1 to Ctrl+9 always), and typing searches. In the credentials picker Enter types the password, Tab types the
username, a Tab, then the password, Ctrl+U types only the username, Ctrl+R reveals the highlighted password for
10 s, Ctrl+C copies it (cleared after 30 s), and Backspace on an empty search drops the context chip (the app or
site name that narrowed the list).

The combinations are constants in `app/src/input.rs`; there is no settings UI yet. **Ctrl+Alt is how AltGr is
reported on many keyboard layouts**, so these chords can collide with a layout's AltGr characters; if a hotkey is
already taken by another program the app says so on stderr and carries on without it.

## What it does to the app in front

- The picker is a `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` window, so the app you were typing in stays
  the foreground window and keeps its selection. Its keys are read by a **low-level keyboard hook that exists only
  while the picker is visible**, which swallows the keys it uses so they do not also reach the app behind it.
  Alt-shortcuts and the Windows key are never swallowed (Alt+Tab still leaves), and the hotkeys above keep working.
- Clips are pasted by writing the clipboard (text as `CF_UNICODETEXT`; PNG as `PNG` + `CF_DIBV5`; other files as
  `CF_HDROP`), sending Ctrl+V, then restoring what was on the clipboard before. What it writes carries
  `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0` and
  `CanUploadToCloudClipboard = 0`, so Win+V history, cloud clipboard and well-behaved clipboard managers skip it.
- Passwords are **typed as Unicode key events** (`SendInput` with `KEYEVENTF_UNICODE`), never put on the clipboard.
  The password is requested from `hushd` at the moment you choose it, not when the list is shown.
- The picker is excluded from screen capture and recording (`WDA_EXCLUDEFROMCAPTURE`).
- Where it opens: the text caret (`GetGUIThreadInfo`), else the focused control, else the pointer, else the middle
  of the window; flipped above the anchor when there is no room below, and kept inside the monitor's work area.
  Per-monitor DPI v2 aware.

## Permissions and limits

No special permission is needed on Windows. Limits that come from the platform:

- **UIPI**: input cannot be injected into windows of programs running as administrator unless Hush does too.
- Apps that draw their own text (some games, remote desktops, some Electron/Chromium builds) do not report a caret,
  so the picker falls back to the focused control or the pointer.
- Clipboard capture of what *you* copy is done by `hushd` (text for now), not by this app.

## Build and run

```powershell
cargo build --release -p hush-daemon -p hush-cli     # at the repo root: hushd.exe and hush.exe
cd apps\windows
cargo test --workspace                               # core logic, formats and client types
cargo build --release -p hush-win                    # target\release\hush-win.exe
$env:HUSH_HOME = "$env:APPDATA\Hush"; .\target\release\hush-win.exe
```

Put `hushd.exe` next to `hush-win.exe` (or on `PATH`) and the app starts it when it is not running.
`hush-win --help` lists the debug flags (`--show clips|passwords --hold SECS` opens a picker without a hotkey;
`--capturable` lifts the capture exclusion for screenshots; `--no-tray`).

`apps/windows` is its own Cargo workspace on purpose: the repository root builds and tests on every OS and must not
pull in Slint. `hush-win-core` holds all the pure logic (placement, filtering, key mapping, popup state, clipboard
byte layouts) and runs its tests on any OS; `hush-win` is the Windows-only program.

## The self-test, and what has actually been verified

`hush-win --selftest --out DIR` (run by `ci/selftest.ps1`, in `.github/workflows/windows-app.yml`) starts nothing
itself: it expects a seeded daemon. It drives the **real** hotkeys, keyboard hook, clipboard and input injection
against a real target window and writes `selftest-report.json` plus screenshots. Every check is reported as pass,
fail or *skipped with the reason*; nothing that could not run is counted as passed.

### Screenshots (from the runner, neutral demo data)

![The clips picker, opened at the caret of Notepad](screenshots/clips-picker.png)
![The credentials picker](screenshots/credentials-picker.png)

### Verified on a real Windows runner

Run [47344897732](https://github.com/emdzej/hush/actions/runs/47344897732) on `windows-latest`: Windows Server 2025
Datacenter, build 26100, an interactive desktop session (session 2, 1024x768, 100% scaling), target app Notepad
(`Edit` control). **56 checks passed, 0 failed, 0 skipped**, plus the launch test below.

- The release build and the 37 `hush-win-core` unit tests, on Windows.
- The three hotkeys register, and the Slint picker window is created with the software renderer (no GPU needed).
- `hushd` is reached over the named pipe; the seeded network (two real daemons, joined and connected) is read.
- **Focus:** opening either picker through the real hotkey does not change `GetForegroundWindow()`.
- **Window styles:** `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` are set, and the display affinity is
  `WDA_EXCLUDEFROMCAPTURE` (and back on after a screenshot).
- **Placement:** Notepad reports a caret; the picker opens exactly below it (caret bottom 147, picker top 153 = 6 px
  gap) with its left edge on the caret, at the position the layout code computed.
- **Keyboard hook:** installed only while a picker is visible and gone after it closes; Up/Down move the selection;
  typed characters reach the picker's search and **not** the Notepad behind it; the list filters; Backspace; Esc closes
  and does not reach Notepad; pressing the hotkey again closes the picker.
- **Pasting:** choosing a clip pastes it into Notepad; **the user's clipboard is restored afterwards** (text, and an
  image with its `PNG`/`CF_DIBV5` formats); the picker closes and focus stays where it was.
- **Typing:** Enter types the password into Notepad, Tab types username + Tab + password, Ctrl+U types only the
  username; **the clipboard sequence number does not change while a password is typed**.
- **Ctrl+Alt+V** pastes the newest clip from another device and restores the clipboard.
- **Context chip:** a window titled "GitHub - Sign in to GitHub" narrows the logins to the two GitHub ones with a chip;
  Backspace on an empty search shows all six again. Ctrl+R reveals/hides the highlighted password only.
- **Copy:** Ctrl+C puts the password on the clipboard marked with the three exclusion formats, and it is **cleared
  after the timeout** (shortened to 3 s for the test; the default is 30 s). This check found a real bug on the first
  attempt, now fixed.
- **Clipboard formats written:** text as `CF_UNICODETEXT`; PNG as `PNG` + `CF_DIBV5`; a file as `CF_HDROP` with its real
  name on disk; all three carry `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` and
  `CanUploadToCloudClipboard`.
- **Screenshots** of both pickers are taken with `PrintWindow` and are not blank.
- **hushd is started when absent:** with no daemon running, `hush-win --launch-test` found `hushd.exe` on `PATH`,
  started it and reached it over the new pipe.
- The tray icon was created (the call succeeded on that desktop).

The runs that led here are part of the record: 47329120867 (the self-test hung on a `Mutex` I locked twice in one
expression; fixed), 47334666357 (46 checks, all passed), 47338384024 (found that a copied password was not cleared
after the timeout; fixed), 47342880899 (cancelled: my PowerShell waited for the `hushd` the launch test starts).

### NOT verified

- **Real hardware and real input:** only one runner image, one (en-US) keyboard layout, and synthetic input from
  `SendInput`. AltGr layouts (Ctrl+Alt collisions), dead keys, IMEs and on-screen keyboards are untested (the code
  handles `VK_PACKET`, but it was not exercised).
- **Other apps as the target:** only Notepad. Browsers, Electron, Office, terminals, remote desktops and elevated
  windows (UIPI) are untested, so which of them report a caret (and so where the picker lands) is unknown.
- **Scaling and monitors:** only 100% on one monitor. Per-monitor DPI, mixed-DPI and multi-monitor placement are
  covered by unit tests of the geometry only. Slint's own scale factor versus the picker's physical size at other
  DPIs has not been looked at.
- **Tray menu:** the icon is created, but the menu's contents and its actions (copy a clip, approve/deny, pause,
  quit) were not clicked, and the icon was not looked at on the taskbar.
- **Pasting images and files into an app:** the clipboard formats are verified, but Notepad cannot receive an image or
  a file, so an actual paste of one was not seen.
- **Whether Windows honours the markers:** we verify the exclusion formats are on the clipboard, not that Win+V
  history or cloud clipboard then skip the item.
- **Windows 10, ARM64, 32-bit**, installers, code signing (SmartScreen), autostart, and use as a daily driver.
- **Focus at start-up:** the picker window is created once when the app starts, which briefly takes focus; the code
  hands focus back to the previous window, but nothing was in the foreground to be stolen from in CI.

