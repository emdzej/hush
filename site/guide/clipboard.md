# Clipboard

Hotkeys paste the latest item from any device, or open a picker of recent copies at the spot where you are typing.

## Two-phase sync

1. **Announce:** each copy sends a small signed record to your devices: type, size, time, origin, hash, and an optional preview.
2. **Fetch:** the content moves only when you paste or pick it, and is verified against its hash.

## Retention

History is kept for **24 hours** by default (configurable). Pinned items stay. Text, images and files are supported; clips are capped at 100 MB by default, and large content moves in 4 MiB pieces.

On macOS, items that the copying app marks as concealed, transient or auto-generated (most password managers do this) are never recorded. Other platforms do not read those flags yet, so use `hush pause` while handling anything sensitive. Anything you send with `hush secret` has no preview and expires after 60 seconds.
