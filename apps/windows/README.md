# Hush for Windows

A tray app (Rust + [Slint](https://slint.dev), no web technology) that puts Hush's clipboard and passwords
under global hotkeys, with a small picker that opens **at the text caret** of the app you are typing in.

It is a thin client: `hushd` (the Rust daemon) does the syncing and the cryptography, and the app talks to it over
the local control channel (a named pipe, `\\.\pipe\hush-<hash of the data directory>`). If `hushd` is not
running, the app starts the one next to it (or on `PATH`).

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

RESULTS_PLACEHOLDER
