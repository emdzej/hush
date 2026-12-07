# Hush for Android

Kotlin and Jetpack Compose (Material 3, dynamic colour), on the same Rust engine as every other platform through UniFFI (`crates/hush-ffi`). Screens mirror the iOS app: first run (create an identity with a name, or join / restore), Clips (state badges, lazy fetch, copy, share, pin), Passwords (masked detail, reveal, copy that clears after 30 s, one-time codes, add / edit / delete, CSV import, encrypted export), Devices (approve / deny, remove), Settings (rename the identity, pause). Plus an Autofill service and a clips keyboard.

## Build

`build-rust.sh` cross-builds `hush-ffi` with cargo-ndk (arm64-v8a and x86_64, API 26) and generates the Kotlin bindings; SQLCipher stays on. Then Gradle (`./gradlew assembleDebug`). The database key and the vault key are wrapped by an Android Keystore AES-256-GCM key (non-exportable) before they touch disk (`hush-keystore::WrappedKeyStore`, `AndroidKeyWrapper.kt`). CI: `.github/workflows/android-app.yml`.

Release: `./gradlew assembleRelease` makes a minified, non-debuggable build signed with the key named by `HUSH_KEYSTORE`, `HUSH_KEYSTORE_PASSWORD`, `HUSH_KEY_ALIAS` and `HUSH_KEY_PASSWORD`; without them the release build is unsigned. CI builds it with a throwaway key and runs it on the emulator (`tests/ci-release.sh`): it starts, and creating an identity reaches the recovery words, so R8 has kept what JNA and UniFFI look up by name. The release workflow takes the real key from the repository secrets and attaches no APK when they are missing. The Gradle wrapper and its distribution are checksum-pinned (`gradle/wrapper`, `gradle/verification-metadata.xml`).

Every build blocks screenshots of the app (`FLAG_SECURE`); only its own instrumented tests lift that, in debug builds. The screen lock is asked for before a password is shown or copied, before export, and before a device is approved or removed; a phone with no screen lock gets a notice instead.

Strings: English is the source. `l10n/gen.py` writes `res/values/strings.xml` and `res/values-pl/strings.xml` (Polish from `apps/l10n/pl.json`, shared with the other apps, with plurals). Run it after changing a string.

## What was verified, and what was not

"Verified" means it ran in GitHub Actions on an API 34 x86_64 emulator (`google_apis`) against a real `hushd` on the runner (the emulator reaches the host at 10.0.2.2), and I read the screenshots. Latest green run: 47483395933 (branch `android`). Everything else is only compiled.

| Area | Status | How |
|---|---|---|
| Cross-build of the engine for Android, bindings, app compiles | Verified | CI `native` and `app` jobs; Kotlin unit tests (`FmtTest`) |
| First run, join a real `hushd` by address, matching 6-digit codes, approval from the host | Verified | `EndToEndTest`; the code in the app is compared with `hush pending` before approving |
| Database key is wrapped by the Keystore (60-byte file, not a plain key) | Verified | asserted in the test |
| Clips: text and image sync, "on demand" badge, lazy image fetch with inline preview, tap to copy (clipboard read back) | Verified | `EndToEndTest` |
| Share sheet for a fetched image | Not verified | intent is built, the chooser itself is not driven |
| Passwords: synced list, masked detail, reveal, copy marked sensitive and cleared after 30 s | Verified | test waits 32 s and reads the clipboard |
| Add a login on the phone, it reaches the host vault | Verified | `hush vault list` on the host |
| One-time codes: add with a setup key, list badge, live code "123 456" with countdown; the host computes a code from the synced secret | Verified | `EndToEndTest` and `hush vault code` in `ci-emulator.sh`; screenshot `07b-otp.png` |
| Wi-Fi networks: add on the phone (a short WPA password is refused on the form), list icon, QR code shown on request; the host shows the network and password and draws its code | Verified | `EndToEndTest` and `hush vault get` / `hush wifi qr` in `ci-emulator.sh`; screenshots `07c`, `07d` |
| Join: the system's "Save this network?" sheet opens with the network | Verified (up to the sheet) | screenshot `07e-wifi-join.png`; the sheet's Save is not pressed, so a real join is not verified |
| Wi-Fi code drawn as a picture and read back with the image reader, non-ASCII name included | Verified | `WifiTest` (2 tests) |
| Wi-Fi: paste a `WIFI:` code, read a QR from a picked image, camera scan | Not verified | the paste and picker buttons are not driven; the camera scan is not built |
| Save typed logins: the fill response carries `SaveInfo`; the service's save path writes a new login, updates a changed password in place and ignores the same one (a site by domain, an app by `android://package`), and the host receives them | Verified | `SaveLoginTest#engineSavesNewChangedAndSame` plus `hush vault list` / `vault get` on the host in `ci-emulator.sh`; `LoginSaverTest` (the decision) |
| The system "Save username and password to Hush?" sheet appears after a login form is submitted, and accepting it stores the login | Verified (on the emulator, a form in the debug build) | `SaveLoginTest#systemSheetOffersToSave`; screenshot `26-save-sheet.png` |
| Save from a real browser or app (web domain, single-page apps, multi-step forms) | Not verified | only a plain form in the debug build was driven; `FLAG_SAVE_ON_ALL_VIEWS_INVISIBLE` and the web domain path are compiled only |
| Bluetooth LE: this phone as a GATT peripheral (advertise, presence, frames both ways), opt-in in Settings | Compiled only | the emulator has no Bluetooth LE; the frame arithmetic and the outbox are unit-tested (`BleFramesTest`); never run against a radio |
| Copy of a one-time code, the clipboard clear | Not verified | same path as the password copy, not exercised separately |
| QR scanning of a setup code | Not built | paste the link or key |
| Devices and Settings screens, rename of the identity (name from the host arrives, rename works) | Verified | `EndToEndTest` |
| Dark theme, dynamic colour, adaptive and monochrome icons, watermark | Verified (screenshots) | monochrome (themed) icon on a real launcher: not seen |
| Polish: switching the app language to `pl` and walking the four tabs | Verified | `PolishTest`, screenshots `30-` to `33-` |
| Create-identity and recovery-phrase screens (no Save to file) | Create flow compiled; first-run screen seen; phrase screen not driven | the test joins instead of creating |
| Restore from the 24 words | Not verified | compiled only |
| Autofill service: the system calls it for a login form and it answers with an authentication entry | Verified (a request arrived and a response was built) | logcat in run 47413732915 |
| Autofill picker: opened with the field ids of a real form it lists the synced login and returns RESULT_OK with a Dataset | Verified | `AutofillTest.pickerAnswersAFillRequest`, screenshot `24-picker-list.png` |
| Autofill: the system dropdown showing "Hush: choose a password" and filling the form | **Not verified** | `AutofillTest.dropdownOffersHush` fails in CI (no dropdown appears with the emulator's Gboard); it is reported separately and does not fail the job. Needs a real device |
| Autofill of one-time-code fields (hints `smsOTPCode` / `2faAppOTPCode`) | Not verified | compiled only |
| Lock-screen gate before reveal / copy / fill | Not verified | the emulator has no lock screen, so the gate has nothing to ask |
| Keyboard (IME) with recent clips | **Compiled only** | enabling an IME in CI was not attempted |
| Real device, other Android versions, tablets, a screen reader | Not verified | |
| Release build (FLAG_SECURE is off in debug builds so CI can screenshot) | Not verified | |

## Notes

- Android lets apps read the clipboard only while they are focused, so Hush sends a copy when you tap the send button in Clips (no background capture). Copied passwords and codes are flagged sensitive (API 33+) and cleared after 30 s.
- The Autofill service never fills by itself: a request is answered with one "authentication required" entry; choosing it opens the lock-screen gate (if the device has one) and the credential list.
