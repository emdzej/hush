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

- **AutoFill, inside Safari (another app):** with Hush switched on under *Settings > General > AutoFill & Passwords >
  AutoFill from* ("Hush: Passwords (filling only)"), tapping the **Passwords** key above the keyboard on a web login page
  offers *Hush* or *Passwords*; choosing Hush lists the logins for `localhost` (host matching works), choosing *Example
  Login* shows the system **Face ID** prompt and then fills the username (`alex@example.com`) and the password field
  (asserted by a UI test; screenshot `screenshots/ios-autofill.png` is taken during the Face ID prompt). The Simulator was
  enrolled in Face ID and a match was sent with `notifyutil -p com.apple.BiometricKit_Sim.pearl.match`, repeated every 2 s
  while the test ran.

**Not verified:**
- **Inline QuickType suggestions and the QuickType fill path** (`prepareInterfaceToProvideCredential`). The Simulator's
  identity store answers `ASCredentialIdentityStore.getState` with `isEnabled = false` and rejects
  `saveCredentialIdentities` with `ASCredentialIdentityStoreErrorDomain` code 0 (internal error) even while Hush is
  switched on and filling works, so the app registers no identities and the bar shows only the Passwords key. Unknown
  whether this is a Simulator limitation; needs a device.
- A real Face ID / passcode prompt on a device (the Simulator's matching was used).
- Tap-driven flows in the app (copy with the 30 s clear, add/delete a password, CSV import, encrypted export), iPad
  layout, a real device, background suspension.
- **Cosmetic:** in the Simulator screenshots the first line of each clip chip in the keyboard looks blurred while the
  device name below it is crisp. Disabling the scroll view's iOS 26 edge effects and not touching `titleLabel` did not
  change it; the cause is unknown.

## What was wrong with AutoFill (so nobody repeats it)

Hush was never offered as an AutoFill provider because of how the entitlement was set up:
1. `com.apple.developer.authentication-services.autofill-credential-provider` must be on **both the app and the
   extension**. The Settings log says it plainly: *"Skipping extension app.hush.ios.autofill because its containing app is
   missing the com.apple.developer.authentication-services.autofill-credential-provider entitlement"* (find it with
   `xcrun simctl spawn booted log stream --level debug --predicate 'process == "Preferences"'` while opening Settings >
   General > AutoFill & Passwords). It had been on the app only, then, in an earlier attempt, on the extension only.
2. Re-signing the build ad hoc with those entitlements in the signature does **not** work: the Simulator then refuses to
   launch the app (`Security policy issue`, `OS_REASON_EXEC`) for `application-identifier`, `keychain-access-groups` and
   the AutoFill entitlement. Use Xcode's normal simulator signing (entitlements live in the Mach-O `__entitlements`
   section; `codesign -d --entitlements -` shows an empty dictionary and that is fine).
3. After changing extension entitlements, install over the old copy so PlugInKit re-reads them, then switch Hush on again
   (a reinstall resets that switch).

Also fixed: choosing a login from the provider's list filled it **without** the Face ID / passcode gate (only the
QuickType path asked). Both paths now authenticate first.

## Testing the extensions (Simulator only)

`HushUITests` drives Safari and Settings. It needs a prepared Simulator: Hush installed and joined to a `hushd` holding
demo data (`-demoJoin "MacBook Pro" -demoFetch YES`), and a page served at `http://localhost:8765/login.html` with fields
labelled *Note*, *Username* and *Password*.

```sh
xcodebuild test -project Hush.xcodeproj -scheme HushUITests -destination 'platform=iOS Simulator,name=iPhone 18 Pro' \
  -only-testing:HushUITests/HushExtensionUITests/testEnableHushKeyboardInSettings      # once
xcodebuild test ... -only-testing:HushUITests/HushExtensionUITests/testKeyboardInsertsAClipIntoAnotherApp
```

`testEnableAutoFillProviderInSettings` switches Hush on (run it after every reinstall), then
`testAutoFillFillsALoginInAnotherApp` fills a login; both skip with an explanation where Hush is not offered as a provider.
The fill test needs Face ID enrolled and matches fired while it runs, e.g. in another shell:
`while true; do xcrun simctl spawn booted notifyutil -p com.apple.BiometricKit_Sim.pearl.match; sleep 2; done`. Writing the
`AppleKeyboards` preference directly did not enable the keyboard; going through Settings did. After reinstalling the app
with changed extension entitlements, install over the old copy so PlugInKit re-reads them.
