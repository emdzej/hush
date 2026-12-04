# How it works

Hush has two equal halves on one engine: a **clipboard manager** and a **password manager**. Both are replicated between the devices that belong to your **identity**.

- Devices discover each other over the LAN (mDNS), a tailnet, or a manual address.
- Every connection is mutually authenticated and end-to-end encrypted.
- Nothing leaves your devices, and there is no telemetry.

**Platforms:** macOS, Windows, Linux, iOS/iPadOS and Android.

::: warning Early development
Hush is being built in the open. The core library (identity, crypto, signed sync log, encrypted storage) exists; transport, discovery and the apps are next.
:::
