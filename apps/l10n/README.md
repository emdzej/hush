# Translations

The apps are written in English; `<lang>.json` holds the other languages (Polish so far), keyed by the
English source string. Apple platforms use String Catalogs built from these files:

| App | Catalog |
|---|---|
| macOS app and its AutoFill / Share extensions | `apps/macos/App/Localizable.xcstrings` |
| iOS app, keyboard, AutoFill and Share extensions | `apps/ios/Shared/Localizable.xcstrings` |

To add or change a string: use a literal in SwiftUI (`Text("…")`, `Button("…")`), or
`String(localized: "…")` anywhere else (menus, alerts, messages, helpers in HushKit). Then rebuild the
catalog from the keys the compiler extracts:

```sh
cd apps/macos && xcodegen generate && xcodebuild -project HushMacApp.xcodeproj -scheme Hush \
  -derivedDataPath /tmp/hush-mac-dd CODE_SIGNING_ALLOWED=NO SWIFT_EMIT_LOC_STRINGS=YES build
../l10n/catalog.py /tmp/hush-mac-dd App/Localizable.xcstrings
```

(iOS: the same with `Hush.xcodeproj`, `-sdk iphonesimulator ARCHS=arm64`, and `Shared/Localizable.xcstrings`.)
The script lists keys that have no translation and translations whose format specifiers (`%@`, `%lld`)
differ from the key. Counts go under `__plurals__` with CLDR categories (Polish: one, few, many, other).

Glossary used in Polish: clip = element (the list is *Schowek*), login entry = hasło, identity =
tożsamość, approve / deny = zatwierdź / odrzuć, recovery phrase = fraza odzyskiwania (24 słowa),
encrypted backup = zaszyfrowana kopia, passphrase = hasło kopii.
