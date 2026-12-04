# Clipboard

Hotkeys paste the latest item from any device, or open a picker of recent copies at the spot where you are typing.

## Two-phase sync

1. **Announce:** each copy sends a small signed record to your devices: type, size, time, origin, hash, and an optional preview.
2. **Fetch:** the content moves only when you paste or pick it, and is verified against its hash.

## Retention

History is kept for **24 hours** by default (configurable). Pinned items stay. Text, images and files are supported; files are capped (100 MB by default).

Items marked concealed by the app that copied them (most password managers do this) are never recorded, and you can deny-list apps.
