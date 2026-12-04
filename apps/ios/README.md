# Hush for iOS and iPadOS

SwiftUI app with the Rust engine embedded (`crates/hush-ffi`), a **Keyboard** extension that offers recent clips, and an
**AutoFill Credential Provider** extension for passwords. iOS has no global shortcuts and does not let apps watch the
clipboard in the background, so you send with a button and paste with the Hush keyboard.

## Build

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios     # Homebrew's Rust has no iOS std; use rustup's
./build-rust.sh            # engine -> HushFFI.xcframework + Swift bindings (SQLCipher stays on, vendored OpenSSL)
xcodegen generate          # Hush.xcodeproj is generated and git-ignored
xcodebuild -project Hush.xcodeproj -scheme Hush -destination 'platform=iOS Simulator,name=iPhone 18 Pro' build
```

Running on a device needs a development team (the app, keyboard and AutoFill extension share a Keychain access group and
an App Group, and the AutoFill extension needs the credential-provider entitlement).

## What has been verified

**In the iOS 27.2 Simulator (iPhone 18 Pro), against a real macOS `hushd`:**
- The app discovers the Mac over mDNS, joins it with matching 6-digit codes after approval, syncs passwords and fetches clips.
- The shared database is encrypted and lives in the App Group container; the extensions' read path (`HushReader`, no
  networking) opens it while the app writes, finds 3 logins and 3 clips, and decrypts a password.
- **Keyboard, inside Safari (another app):** with Hush Clips added through *Settings > General > Keyboard > Keyboards >
  Add New Keyboard* and chosen from the globe key's picker, the chips from the Mac appear; tapping the
  `https://example.com/pricing` chip inserts that text into a field on a web page (asserted by a UI test, screenshot in
  `screenshots/ios-keyboard.png`). It works **without Full Access**, its footprint was 28 MB (limit is about 48 MB) and it
  held no network sockets.

**Not verified:**
- **AutoFill (the QuickType bar, the Passwords key, filling a login in another app).** In this Simulator Hush is never
  offered as an AutoFill provider: *Settings > General > AutoFill & Passwords > AutoFill from* lists only Apple's
  "Passwords", and `ASCredentialIdentityStore.shared.getState` reports `isEnabled = false`. The extension is installed,
  registered with PlugInKit (`pluginkit` lists it), discovered by the Settings app, and elected (`pluginkit -e use`). I do
  not know whether this is a Simulator limitation or a remaining configuration problem; it needs a real device.
  What this session did find and fix: the `autofill-credential-provider` entitlement was only on the app target and must
  be on the extension (iOS checks it there), so Hush could never have been listed. The fill path itself
  (`CredentialProviderViewController`: matching by host, the Face ID / passcode gate, returning the credential) has
  therefore never run.
- Tap-driven flows in the app (copy with the 30 s clear, add/delete a password, CSV import, encrypted export), iPad
  layout, a real device, background suspension.
- **Cosmetic:** in the Simulator screenshots the first line of each clip chip in the keyboard looks blurred while the
  device name below it is crisp. Disabling the scroll view's iOS 26 edge effects and not touching `titleLabel` did not
  change it; the cause is unknown.

## Testing the extensions (Simulator only)

`HushUITests` drives Safari and Settings. It needs a prepared Simulator: Hush installed and joined to a `hushd` holding
demo data (`-demoJoin "MacBook Pro" -demoFetch YES`), and a page served at `http://localhost:8765/login.html` with fields
labelled *Note*, *Username* and *Password*.

```sh
xcodebuild test -project Hush.xcodeproj -scheme HushUITests -destination 'platform=iOS Simulator,name=iPhone 18 Pro' \
  -only-testing:HushUITests/HushExtensionUITests/testEnableHushKeyboardInSettings      # once
xcodebuild test ... -only-testing:HushUITests/HushExtensionUITests/testKeyboardInsertsAClipIntoAnotherApp
```

The AutoFill tests skip themselves with an explanation where Hush is not offered as a provider. Writing the
`AppleKeyboards` preference directly did not enable the keyboard; going through Settings did. After reinstalling the app
with changed extension entitlements, install over the old copy so PlugInKit re-reads them.
