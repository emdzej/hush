# App Store materials: Hush for iPhone and iPad

Text fields are in `metadata/` (the `fastlane deliver` layout); framed screenshots go to `screenshots/`
(not committed: regenerate them).

## Identity

| Field | Value |
|---|---|
| Bundle ID | `pl.emdzej.hush` (extensions `.keyboard`, `.autofill`, `.share`) |
| App group | `group.pl.emdzej.hush` |
| Name | Hush: Clipboard & Passwords (`metadata/en-US/name.txt`); home-screen label: Hush |
| SKU | `hush-ios` |
| Primary language | English (U.S.), with Polish (`metadata/pl/`) |
| Category | Productivity, secondary Utilities |
| Price | USD 4.99 (base country United States, other storefronts follow Apple's equalisation); **not in France** until an ANSSI encryption declaration exists |
| Copyright | 2026 Michał Jaskólski |

## Screenshots

```sh
STORE=1 HUSH_LANG=en ../screenshots/take.sh "iPhone 18 Pro Max"         # and HUSH_LANG=pl,
STORE=1 HUSH_LANG=en ../screenshots/take.sh "iPad Pro 13-inch (M5)"     # for both simulators
./frame.py        # target/appstore/<simulator>/<lang>/ -> screenshots/<locale>/{iphone,ipad}-NN-name.png
```

`take.sh` runs a local demo hushd ("MacBook Pro", identity "Alex") and drives a Debug build in a headless
simulator; nothing real is shown. Captions are in `frame.py`. Sizes: iPhone 1320 × 2868, iPad 2064 × 2752.

## Upload

With an App Store Connect API key in a fastlane JSON (`key_id`, `issuer_id`, `key`; keep it outside the repo):

```sh
fastlane deliver --api_key_path /path/to/key.json --app_identifier pl.emdzej.hush --platform ios \
  --app_version 0.2.0 --metadata_path ./metadata --screenshots_path ./screenshots \
  --skip_binary_upload true --overwrite_screenshots true --submit_for_review false \
  --run_precheck_before_submit false --force true
```

The build itself goes up with `xcodebuild -exportArchive` (method `app-store-connect`, destination `upload`).

## By hand in App Store Connect

- **App Privacy:** Data Not Collected.
- **Age rating:** None or No everywhere (4+).
- **Export compliance:** asked for each build: standard encryption algorithms, not available in France.
  `Info.plist` has no `ITSAppUsesNonExemptEncryption` on purpose (SECURITY-REVIEW L36).
- **App Review:** notes from `review_notes.txt`, plus your name, phone and email (deliver needs all four together, so they are entered by hand).
