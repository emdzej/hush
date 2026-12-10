# Mac App Store materials: Hush for Mac

The Mac app shares the iPhone and iPad app's App Store record (bundle ID `pl.emdzej.hush`, universal purchase):
name, subtitle, categories, privacy, price and availability are set once, in `apps/ios/AppStore/`. Here are the
macOS version's own text (`metadata/`) and its screenshots.

## Build and upload

```sh
cd apps/macos && APPSTORE=1 ./build-app.sh     # archive, sign for the Mac App Store, upload
```

Raise `CURRENT_PROJECT_VERSION` in `apps/macos/project.yml` for every upload of the same version. Export
compliance is answered for each build in App Store Connect, as for iOS (SECURITY-REVIEW L36).

## Screenshots

```sh
./take.sh && HUSH_LANG=pl ./take.sh   # demo data only; windows appear on screen while it runs
./frame.py                            # target/appstore/mac/<lang>/ -> screenshots/<locale>/mac-NN-name.png
```

`take.sh` gives the Debug app's sandboxed `hushd` a demo identity ("Alex": "MacBook Pro", an iPhone and a ThinkPad
run by the `hush` CLI over 127.0.0.1, no mDNS), and the app's driver (`--drive store`) shows each screen while
`screencapture -l` takes the window; the Devices page shows fixed demo addresses. The container is wiped before
and after. 2880 × 1800.

## Text and screenshots in App Store Connect

`fastlane deliver --platform osx` stops when the version has no App Review details yet, so the macOS version's
text and screenshots were set through the App Store Connect API (version localizations, an `APP_DESKTOP`
screenshot set per locale). By hand: App Review notes (`apps/ios/AppStore/review_notes.txt`) and contact details,
the build, and its export compliance.
